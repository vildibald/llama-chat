//! llama-chat as an app, see docs/desktop.md. The window shows the page of the server, and this
//! process connects the MCP servers on this computer, also without the window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod consent;
mod control;
mod local;
mod login;
mod path;
mod window;

use std::{env, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result};
use llama_chat_connect::files::Files;
use tauri::{
    AppHandle, Manager, RunEvent,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tokio::time::timeout;

use crate::{
    control::{Computer, Control},
    local::Local,
    login::Logins,
    window::StopItem,
};

/// Ends the app that runs already.
const QUIT: &str = "--quit";
const TRAY: &str = "tray";
/// For servers that do not want to end.
const PATIENCE: Duration = Duration::from_secs(8);

fn main() -> Result<()> {
    let wants_to_quit = |arguments: &[String]| arguments.iter().any(|argument| argument == QUIT);
    let files = match env::var_os("LLAMA_CHAT_CONNECT_DIR") {
        Some(dir) => Files::new(PathBuf::from(dir)),
        None => Files::usual()?,
    };
    let app = tauri::Builder::default()
        // The first plugin, so that a second app does nothing else.
        .plugin(tauri_plugin_single_instance::init(
            move |app, arguments, _| {
                if wants_to_quit(&arguments) {
                    app.exit(0);
                } else {
                    window::show(app);
                }
            },
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Logins::default())
        .invoke_handler(tauri::generate_handler![
            commands::server,
            commands::choose_server,
            commands::state,
            commands::pair,
            commands::add_server,
            commands::remove_server,
            commands::set_disabled,
            commands::login,
            commands::set_control,
            commands::show_window,
            commands::stop_control,
            commands::change_server,
            commands::close_window,
        ])
        .setup(move |app| {
            let app = app.handle();
            let files = Arc::new(files);
            let control = Control::of(Computer {
                app: app.clone(),
                #[cfg(target_os = "linux")]
                files: Arc::clone(&files),
            });
            app.manage(Local::new(files, control::start(Arc::clone(&control))));
            app.manage(control);
            if wants_to_quit(&env::args().collect::<Vec<_>>()) {
                app.exit(0);
                return Ok(());
            }
            add_tray(app)?;
            window::show(app);
            let app = app.clone();
            tauri::async_runtime::spawn(async move { app.state::<Local>().start().await });
            Ok(())
        })
        .build(tauri::generate_context!())
        .context("starting the app")?;
    app.run(|app, event| match event {
        // The last window was closed. Without a code, nobody has asked to quit.
        RunEvent::ExitRequested {
            code: None, api, ..
        } if app.state::<Local>().is_needed() => {
            api.prevent_exit();
            in_background(app, true);
        }
        RunEvent::Exit => {
            let local = app.state::<Local>();
            let _ = tauri::async_runtime::block_on(async { timeout(PATIENCE, local.stop()).await });
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show(app),
        _ => {}
    });
    Ok(())
}

fn add_tray(app: &AppHandle) -> Result<()> {
    let open = MenuItem::with_id(app, "open", "Open llama-chat", true, None::<&str>)?;
    let stop = MenuItem::with_id(
        app,
        "stop",
        "Stop the model on this computer",
        false,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let icon = app.default_window_icon().context("the icon is missing")?;
    let tray = TrayIconBuilder::with_id(TRAY)
        .icon(icon.clone())
        .tooltip("llama-chat")
        .menu(&Menu::with_items(app, &[&open, &stop, &quit])?)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => window::show(app),
            "stop" => {
                let control = Arc::clone(&app.state::<Arc<Control>>());
                tauri::async_runtime::spawn(async move { control.stop().await });
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    tray.set_visible(false)?;
    app.manage(StopItem(stop));
    Ok(())
}

/// Without a window, the icon in the tray shows that the app still runs.
fn in_background(app: &AppHandle, is_hidden: bool) {
    if let Some(tray) = app.tray_by_id(TRAY) {
        let _ = tray.set_visible(is_hidden);
    }
    #[cfg(target_os = "macos")]
    {
        use tauri::ActivationPolicy::{Accessory, Regular};
        let _ = app.set_activation_policy(if is_hidden { Accessory } else { Regular });
    }
}
