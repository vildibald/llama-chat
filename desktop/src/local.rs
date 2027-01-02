//! What this computer has: the address of the server, and the MCP servers that are connected to it.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::PathBuf,
    sync::{
        Arc, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result, bail};
use llama_chat_connect::{
    files::{Files, How},
    pair::{self, NameTaken},
    relay::{Relay, Source, Start, Status},
};
use serde::Serialize;
use tokio::sync::{Mutex, OnceCell};
use url::Url;

use crate::{
    control::{self, Allowed},
    path,
};

/// Of [`State`]. The server can be older or newer than the app.
const VERSION: u32 = 1;
/// How many other names a computer tries.
const NAMES: u32 = 9;
/// The server that controls the desktop.
const CONTROL: &str = "desktop";

pub struct Local {
    files: Arc<Files>,
    /// The server inside of the app, which controls the desktop.
    control: Start,
    /// Why it cannot run on this computer.
    obstacle: OnceCell<Option<String>>,
    /// Held during changes, so that there is only one at a time.
    connected: Mutex<Option<Connected>>,
    /// The same, for a look without waiting.
    relay: RwLock<Option<Arc<Relay>>>,
    /// Whether servers are connected, so the app goes on without a window.
    is_needed: AtomicBool,
    problem: RwLock<Option<String>>,
}

struct Connected {
    relay: Arc<Relay>,
    /// No other program may connect this computer meanwhile.
    _lock: File,
}

/// What the page sees. It has no secrets: arguments, variables and addresses could contain some.
#[derive(Serialize)]
pub struct State {
    version: u32,
    /// The name of this computer in llama-chat, if it belongs to this server.
    computer: Option<String>,
    problem: Option<String>,
    servers: Vec<Server>,
    control: Option<Desktop>,
}

/// Whether models can control this computer.
#[derive(Serialize)]
struct Desktop {
    enabled: bool,
    /// Why it is not possible.
    obstacle: Option<String>,
}

impl State {
    pub const fn has_problem(&self) -> bool {
        self.problem.is_some()
    }
}

#[derive(Serialize)]
struct Server {
    name: String,
    /// The program, or the host of the address.
    about: String,
    disabled: bool,
    /// Unset if it does not run.
    status: Option<&'static str>,
    reason: String,
}

fn server(name: String, how: &How, disabled: bool, status: Option<&Status>) -> Server {
    let about = match how {
        How::Command { command, .. } => command.clone(),
        How::Address { url, .. } => Url::parse(url)
            .ok()
            .and_then(|url| Some(url.host_str()?.to_owned()))
            .unwrap_or_default(),
    };
    let (status, reason) = match status {
        None => (None, String::new()),
        Some(Status::Starting) => (Some("starting"), String::new()),
        Some(Status::Connected) => (Some("connected"), String::new()),
        Some(Status::Waiting(reason, _)) => (Some("waiting"), reason.clone()),
        Some(Status::Refused(reason)) => (Some("refused"), (*reason).to_owned()),
    };
    Server {
        name,
        about,
        disabled,
        status,
        reason,
    }
}

impl Local {
    pub fn new(files: Arc<Files>, control: Start) -> Self {
        Self {
            files,
            control,
            obstacle: OnceCell::new(),
            connected: Mutex::default(),
            relay: RwLock::default(),
            is_needed: AtomicBool::new(false),
            problem: RwLock::default(),
        }
    }

    fn address_path(&self) -> PathBuf {
        self.files.servers_path().with_file_name("app.json")
    }

    /// The server that the user has chosen, here or for llama-chat-connect.
    pub fn address(&self) -> Option<Url> {
        let chosen = fs::read_to_string(self.address_path()).ok();
        let chosen = chosen.map_or_else(
            || self.files.login().ok().map(|login| login.url),
            |text| serde_json::from_str(&text).ok(),
        );
        pair::check(&chosen?).ok()
    }

    pub fn set_address(&self, address: Option<&Url>) -> Result<()> {
        let path = self.address_path();
        let text = serde_json::to_string(address.map_or("", Url::as_str))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    }

    /// Whether the app has something to do without a window.
    pub fn is_needed(&self) -> bool {
        self.is_needed.load(Ordering::Relaxed)
    }

    /// Connects the servers as the files say. The page shows what does not work.
    pub async fn start(&self) {
        let mut connected = self.connected.lock().await;
        let result = self.update(&mut connected).await;
        drop(connected);
        let problem = result.err().map(|error| format!("{error:#}"));
        *self.problem.write().unwrap_or_else(PoisonError::into_inner) = problem;
    }

    async fn update(&self, connected: &mut Option<Connected>) -> Result<()> {
        if !self.is_paired() {
            return Ok(());
        }
        let configured = self.files.enabled()?.into_iter();
        let mut servers: BTreeMap<_, Source> =
            configured.map(|(name, how)| (name, how.into())).collect();
        if Allowed::load(&self.files).enabled {
            let inside = Source::Inside(Start::clone(&self.control));
            if servers.insert(CONTROL.to_owned(), inside).is_some() {
                bail!(
                    "The app needs the name {CONTROL:?} for the control of this computer. Give \
                     your server another one in {}",
                    self.files.servers_path().display()
                );
            }
        }
        let is_needed = !servers.is_empty();
        if is_needed && connected.is_none() {
            let lock = self.files.lock()?;
            let relay = Relay::new(self.files.login()?, path::of_user().await);
            let relay = Arc::new(relay);
            self.show(Some(Arc::clone(&relay)));
            *connected = Some(Connected { relay, _lock: lock });
        }
        if let Some(Connected { relay, .. }) = connected {
            relay.set(servers);
        }
        self.is_needed.store(is_needed, Ordering::Relaxed);
        Ok(())
    }

    fn show(&self, relay: Option<Arc<Relay>>) {
        *self.relay.write().unwrap_or_else(PoisonError::into_inner) = relay;
    }

    pub async fn stop(&self) {
        let mut connected = self.connected.lock().await;
        self.end(&mut connected).await;
    }

    async fn end(&self, connected: &mut Option<Connected>) {
        if let Some(Connected { relay, _lock }) = connected.take() {
            relay.stop().await;
        }
        self.show(None);
        self.is_needed.store(false, Ordering::Relaxed);
    }

    /// Whether this computer belongs to the chosen server, and not to another one.
    fn is_paired(&self) -> bool {
        let login = self.files.login().ok();
        let of_login = login.and_then(|login| Url::parse(&login.url).ok());
        of_login.is_some_and(|url| {
            let chosen = self.address();
            chosen.is_some_and(|chosen| chosen.origin() == url.origin())
        })
    }

    pub async fn pair(&self, code: &str) -> Result<()> {
        let mut connected = self.connected.lock().await;
        let address = self.address().context("there is no server yet")?;
        let own = pair::own_name();
        let mut login = pair::pair(address.as_str(), code, Some(own.clone())).await;
        for number in 2..=NAMES {
            if !matches!(&login, Err(error) if error.is::<NameTaken>()) {
                break;
            }
            // In front, because long names are cut off.
            let name = format!("{number}-{own}");
            login = pair::pair(address.as_str(), code, Some(name)).await;
        }
        let login = login?;
        self.end(&mut connected).await;
        self.files.save_login(&login)?;
        drop(connected);
        self.start().await;
        Ok(())
    }

    pub async fn add(&self, name: &str, how: &How) -> Result<()> {
        let change = self.connected.lock().await;
        self.files.add(name, how)?;
        drop(change);
        self.start().await;
        Ok(())
    }

    pub async fn remove(&self, name: &str) -> Result<()> {
        let change = self.connected.lock().await;
        self.files.remove(name)?;
        drop(change);
        self.start().await;
        Ok(())
    }

    pub async fn set_disabled(&self, name: &str, is_disabled: bool) -> Result<()> {
        let change = self.connected.lock().await;
        self.files.set_disabled(name, is_disabled)?;
        drop(change);
        self.start().await;
        Ok(())
    }

    /// Lets models control this computer, or not any more.
    pub async fn set_control(&self, is_enabled: bool) -> Result<()> {
        let change = self.connected.lock().await;
        let mut allowed = Allowed::load(&self.files);
        allowed.enabled = is_enabled;
        allowed.save(&self.files)?;
        drop(change);
        self.start().await;
        Ok(())
    }

    /// The system asks again which screen it is.
    pub fn forget_screen(&self) -> Result<()> {
        Allowed::forget_screen(&self.files)
    }

    /// Finds out whether this computer can be controlled.
    pub async fn look(&self) {
        let obstacle = self.obstacle.get_or_init(async || {
            let checked = control::check().await;
            checked.err().map(|error| format!("{error:#}"))
        });
        obstacle.await;
    }

    pub fn has(&self, name: &str) -> Result<bool> {
        if name == CONTROL {
            return Ok(true);
        }
        let entries = self.files.entries()?;
        Ok(entries.iter().any(|entry| entry.name == name))
    }

    pub fn state(&self) -> State {
        let relay = self.relay.read().unwrap_or_else(PoisonError::into_inner);
        let status = relay.as_ref().map_or_else(BTreeMap::new, |r| r.status());
        drop(relay);
        let mut problem = self
            .problem
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let entries = self.files.entries().unwrap_or_else(|error| {
            problem = Some(format!("{error:#}"));
            Vec::new()
        });
        let servers = entries.into_iter().map(|entry| {
            let status = status.get(&entry.name).filter(|_| !entry.is_disabled);
            server(entry.name, &entry.how, entry.is_disabled, status)
        });
        let login = self.files.login().ok().filter(|_| self.is_paired());
        State {
            version: VERSION,
            computer: login.map(|login| login.name),
            problem,
            servers: servers.collect(),
            control: self.obstacle.get().map(|obstacle| Desktop {
                enabled: Allowed::load(&self.files).enabled,
                obstacle: obstacle.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use llama_chat_connect::files::Login;
    use tauri::async_runtime::block_on;

    use super::*;

    fn local() -> (tempfile::TempDir, Local) {
        let dir = tempfile::tempdir().unwrap();
        let local = Local::new(
            Arc::new(Files::new(dir.path().to_owned())),
            Arc::new(|_| {}),
        );
        (dir, local)
    }

    fn save_login(local: &Local, url: &str) {
        let login = Login {
            url: url.to_owned(),
            token: "secret-token".to_owned(),
            name: "pc".to_owned(),
        };
        local.files.save_login(&login).unwrap();
    }

    #[test]
    fn the_server_is_that_of_the_login_until_the_user_chooses() {
        let (_dir, local) = local();
        assert_eq!(local.address(), None);
        save_login(&local, "http://127.0.0.1:1/");
        assert_eq!(local.address().unwrap().as_str(), "http://127.0.0.1:1/");
        assert!(local.is_paired());
        let other = Url::parse("https://other.example/").unwrap();
        local.set_address(Some(&other)).unwrap();
        assert_eq!(local.address(), Some(other));
        // The token is for another server, so nothing is connected.
        assert!(!local.is_paired());
        block_on(local.start());
        assert!(!local.is_needed() && local.state().computer.is_none());
        local.set_address(None).unwrap();
        assert_eq!(local.address(), None);
    }

    #[test]
    fn the_page_sees_no_secrets() {
        let (_dir, local) = local();
        save_login(&local, "http://127.0.0.1:1/");
        let args = ["--key=secret-argument".to_owned()];
        let variables = vec![("KEY".to_owned(), "secret-variable".to_owned())];
        let how = How::command("does-not-exist", &args, variables);
        block_on(async {
            local.add("one", &how).await.unwrap();
            let url = "http://user:secret-password@host/mcp?key=secret-query";
            local.add("two", &How::address(url.into())).await.unwrap();
            local.set_disabled("two", true).await.unwrap();
        });
        let state = serde_json::to_value(local.state()).unwrap();
        assert!(!state.to_string().contains("secret"), "{state}");
        assert_eq!(state["computer"], "pc");
        assert_eq!(state["servers"][0]["about"], "does-not-exist");
        assert!(state["servers"][0]["status"].is_string());
        assert_eq!(state["servers"][1]["about"], "host");
        assert!(state["servers"][1]["status"].is_null());
        assert!(local.is_needed());

        block_on(local.remove("one")).unwrap();
        assert!(!local.is_needed(), "only a disabled one is left");
        block_on(local.stop());
    }

    #[test]
    fn the_control_of_the_desktop_is_a_server_as_well() {
        let (_dir, local) = local();
        save_login(&local, "http://127.0.0.1:1/");
        assert!(local.has("desktop").unwrap(), "the name is taken");
        block_on(async {
            local.start().await;
            assert!(!local.is_needed(), "nobody has allowed it");
            local.set_control(true).await.unwrap();
        });
        assert!(local.is_needed());
        let state = serde_json::to_value(local.state()).unwrap();
        assert_eq!(state["servers"], serde_json::json!([]));
        let how = How::address("http://a/mcp".to_owned());
        block_on(local.add("desktop", &how)).unwrap();
        let problem = local.state().problem.unwrap();
        assert!(problem.contains("another one"), "{problem}");
        block_on(async {
            local.remove("desktop").await.unwrap();
            local.set_control(false).await.unwrap();
        });
        assert!(!local.is_needed() && !local.state().has_problem());
        block_on(local.stop());
    }

    #[test]
    fn says_if_another_program_connects_this_computer() {
        let (_dir, local) = local();
        save_login(&local, "http://127.0.0.1:1/");
        let lock = local.files.lock().unwrap();
        let how = How::address("http://a/mcp".to_owned());
        block_on(local.add("a", &how)).unwrap();
        let problem = local.state().problem.unwrap();
        assert!(problem.contains("connected already"), "{problem}");
        drop(lock);
        block_on(async {
            // A program that another test starts has the lock, too, for a moment.
            for _ in 0..100 {
                local.start().await;
                if !local.state().has_problem() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        });
        assert_eq!(local.state().problem, None);
        block_on(local.stop());
    }
}
