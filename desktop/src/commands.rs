//! What pages can ask for. Each command has to be granted to a page, see `window.rs`.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use llama_chat_connect::{
    files::{How, plain_name},
    pair,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager as _, State as Managed, WebviewWindow};
use tauri_plugin_dialog::{DialogExt as _, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_opener::OpenerExt as _;
use url::Url;

use crate::{
    consent,
    control::{self, Control},
    local::{Local, State},
    login::{Login, Logins, Made},
    window,
};

const PATIENCE: Duration = Duration::from_secs(10);

/// Shown to the user by the page.
#[derive(Serialize)]
pub struct Problem {
    message: String,
    address: String,
}

fn say(error: &anyhow::Error) -> String {
    format!("{error:#}")
}

/// Whether a llama-chat answers there.
async fn check(address: &str) -> Result<Url, String> {
    let url = pair::check(address.trim()).map_err(|error| say(&error))?;
    let health = url.join("healthz").map_err(|error| error.to_string())?;
    let client = reqwest::Client::builder().timeout(PATIENCE).build();
    let client = client.map_err(|error| error.to_string())?;
    match client.get(health).send().await {
        Ok(response) if response.status().is_success() => Ok(url),
        Ok(response) => Err(format!("{url} answers {}.", response.status())),
        Err(_) => Err(format!("{url} does not answer.")),
    }
}

async fn enter(app: &AppHandle, address: &str) -> Result<String, Problem> {
    let problem = |message| Problem {
        message,
        address: address.to_owned(),
    };
    let url = check(address).await.map_err(problem)?;
    let local = app.state::<Local>();
    local
        .set_address(Some(&url))
        .and_then(|()| window::grant(app, &url))
        .map_err(|error| problem(say(&error)))?;
    Ok(url.into())
}

/// Where to go, or nothing before the first choice.
#[tauri::command]
pub async fn server(app: AppHandle) -> Result<Option<String>, Problem> {
    let Some(url) = app.state::<Local>().address() else {
        return Ok(None);
    };
    enter(&app, url.as_str()).await.map(Some)
}

#[tauri::command]
pub async fn choose_server(app: AppHandle, address: String) -> Result<String, Problem> {
    let trimmed = address.trim();
    // Nobody types this.
    let address = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let url = enter(&app, &address).await?;
    app.state::<Local>().start().await;
    Ok(url)
}

/// Forgets the server. The app starts again, because what the old one may do cannot be taken back.
#[tauri::command]
pub async fn change_server(app: AppHandle) -> Result<(), String> {
    only_the_user(&app)?;
    let local = app.state::<Local>();
    local.set_address(None).map_err(|error| say(&error))?;
    local.stop().await;
    app.restart()
}

#[tauri::command]
pub async fn state(local: Managed<'_, Local>) -> Result<State, String> {
    local.look().await;
    let state = local.state();
    if state.has_problem() {
        // It can be over, such as another program that has ended.
        local.start().await;
        return Ok(local.state());
    }
    Ok(state)
}

#[tauri::command]
pub async fn pair(app: AppHandle, local: Managed<'_, Local>, code: String) -> Result<(), String> {
    only_the_user(&app)?;
    local.pair(&code).await.map_err(|error| say(&error))
}

/// A model could press the buttons itself as long as it controls the computer.
fn only_the_user(app: &AppHandle) -> Result<(), String> {
    if app.state::<Arc<Control>>().is_active() {
        return Err("This is not possible while a model controls this computer.".to_owned());
    }
    Ok(())
}

/// Lets models control this computer, or not any more. Returns whether the user wants it so, in a
/// window that no page can reach.
#[tauri::command]
pub async fn set_control(
    app: AppHandle,
    window: WebviewWindow,
    enabled: bool,
) -> Result<bool, String> {
    only_the_user(&app)?;
    let local = app.state::<Local>();
    if enabled {
        control::check().await.map_err(|error| say(&error))?;
        let question = app
            .dialog()
            .message(consent::CONTROL)
            .title("Let models use this computer?")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Allow".to_owned(),
                "Cancel".to_owned(),
            ))
            .parent(&window);
        let is_allowed = tauri::async_runtime::spawn_blocking(move || question.blocking_show());
        if !is_allowed.await.unwrap_or(false) {
            return Ok(false);
        }
        local.forget_screen().map_err(|error| say(&error))?;
        let control = Arc::clone(&app.state::<Arc<Control>>());
        control.prepare().await.map_err(|error| say(&error))?;
    }
    let set = local.set_control(enabled).await;
    set.map_err(|error| say(&error))?;
    Ok(true)
}

/// Brings the window back when a model controls the computer, and the user has to allow another tool.
#[tauri::command]
#[allow(clippy::needless_pass_by_value, reason = "commands get it like this")]
pub fn show_window(app: AppHandle) {
    if app.state::<Arc<Control>>().is_active() {
        window::show(&app);
    }
}

#[tauri::command]
pub async fn stop_control(control: Managed<'_, Arc<Control>>) -> Result<(), String> {
    control.stop().await;
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct New {
    name: String,
    /// Or a command.
    url: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
}

impl New {
    fn how(self) -> Result<How, String> {
        match (self.command, self.url) {
            (Some(command), None) if !command.is_empty() => Ok(How::command(
                &command,
                &self.args,
                self.env.into_iter().collect(),
            )),
            (None, Some(url)) => match Url::parse(&url) {
                Ok(parsed) if matches!(parsed.scheme(), "http" | "https") => Ok(How::address(url)),
                _ => Err("The address must begin with http:// or https://.".to_owned()),
            },
            _ => Err("A server needs a command or an address.".to_owned()),
        }
    }
}

/// Returns whether the user allows it, in a window that no page can reach.
#[tauri::command]
pub async fn add_server(
    app: AppHandle,
    window: WebviewWindow,
    local: Managed<'_, Local>,
    server: New,
) -> Result<bool, String> {
    only_the_user(&app)?;
    let name = plain_name(&server.name);
    if name.is_empty() {
        return Err("A name needs letters or digits.".to_owned());
    }
    if local.has(&name).map_err(|error| say(&error))? {
        return Err(format!("There is a server {name:?} already."));
    }
    let how = server.how()?;
    let question = consent::question(&name, &how).ok_or(
        "This is too long to be shown. Add it to servers.json yourself, see the documentation.",
    )?;
    let dialog = app
        .dialog()
        .message(question)
        .title("Allow a new MCP server?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Allow".to_owned(),
            "Cancel".to_owned(),
        ))
        .parent(&window);
    let is_allowed = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show());
    if !is_allowed.await.unwrap_or(false) {
        return Ok(false);
    }
    local.add(&name, &how).await.map_err(|error| say(&error))?;
    Ok(true)
}

#[tauri::command]
pub async fn remove_server(local: Managed<'_, Local>, name: String) -> Result<(), String> {
    local.remove(&name).await.map_err(|error| say(&error))
}

#[tauri::command]
pub async fn set_disabled(
    app: AppHandle,
    local: Managed<'_, Local>,
    name: String,
    disabled: bool,
) -> Result<(), String> {
    only_the_user(&app)?;
    let set = local.set_disabled(&name, disabled).await;
    set.map_err(|error| say(&error))
}

/// Logs in with the browser of the user. An error is a code that the page has a text for.
#[tauri::command]
pub async fn login(app: AppHandle, logins: Managed<'_, Logins>) -> Result<Made, String> {
    let stop = logins.begin();
    let begun = async {
        let server = app.state::<Local>().address();
        let server = server.ok_or_else(|| anyhow::anyhow!("there is no server yet"))?;
        let login = Login::begin().await?;
        let address = login.address(&server)?;
        app.opener().open_url(address, None::<&str>)?;
        anyhow::Ok(login)
    };
    let login = begun.await.map_err(|error| {
        eprintln!("cannot log in: {error:#}");
        "no-browser".to_owned()
    })?;
    let made = login.end(stop).await;
    if let Some(window) = app.get_webview_window(window::MAIN) {
        let _ = window.set_focus();
    }
    made
}

/// The page answers whether something would be lost, see `window.rs`.
#[tauri::command]
pub async fn close_window(app: AppHandle, window: WebviewWindow, lost: bool) {
    if lost {
        let dialog = app
            .dialog()
            .message("An answer is still coming, or a picture is not saved.")
            .title("Close llama-chat?")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Close".to_owned(),
                "Cancel".to_owned(),
            ))
            .parent(&window);
        let is_sure = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show());
        if !is_sure.await.unwrap_or(true) {
            window::stay_open();
            return;
        }
    }
    let _ = window.destroy();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn how(json: &str) -> Result<How, String> {
        serde_json::from_str::<New>(json).unwrap().how()
    }

    #[test]
    fn a_new_server_is_a_command_or_an_address() {
        let command = how(r#"{"name": "a", "command": "uvx", "args": ["x"], "env": {"A": "b"}}"#);
        let variables = vec![("A".to_owned(), "b".to_owned())];
        assert_eq!(
            command.unwrap(),
            How::command("uvx", &["x".to_owned()], variables)
        );
        how(r#"{"name": "a", "url": "http://localhost:1/mcp"}"#).unwrap();
        for wrong in [
            r#"{"name": "a"}"#,
            r#"{"name": "a", "command": ""}"#,
            r#"{"name": "a", "url": "file:///etc/passwd"}"#,
            r#"{"name": "a", "url": "http://a", "command": "b"}"#,
        ] {
            assert!(how(wrong).is_err(), "{wrong}");
        }
    }
}
