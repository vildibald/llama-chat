//! What this computer remembers: the login, and the servers in the format that Claude Desktop has.

use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions, TryLockError},
    io::{ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

const MAX_NAME: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Login {
    pub url: String,
    pub token: String,
    /// Of this computer.
    pub name: String,
}

/// How to reach a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum How {
    Command {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        env: BTreeMap<String, String>,
    },
    Address {
        url: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        headers: BTreeMap<String, String>,
    },
}

impl How {
    #[must_use]
    pub fn command(command: &str, args: &[String], env: Vec<(String, String)>) -> Self {
        Self::Command {
            command: command.to_owned(),
            args: args.to_vec(),
            env: env.into_iter().collect(),
        }
    }

    #[must_use]
    pub const fn address(url: String) -> Self {
        Self::Address {
            url,
            headers: BTreeMap::new(),
        }
    }
}

pub struct Files {
    dir: PathBuf,
}

/// A server as the file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// In llama-chat.
    pub name: String,
    pub how: How,
    pub is_disabled: bool,
}

/// Makes a name that llama-chat accepts: a-z, 0-9 and -.
#[must_use]
pub fn plain_name(name: &str) -> String {
    let mut plain = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            plain.push(c.to_ascii_lowercase());
        } else if !plain.is_empty() && !plain.ends_with('-') {
            plain.push('-');
        }
    }
    plain.truncate(MAX_NAME);
    plain.trim_end_matches('-').to_owned()
}

impl Files {
    #[must_use]
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The folder that all programs for this computer share.
    ///
    /// # Errors
    ///
    /// When the system has no folder for settings.
    pub fn usual() -> Result<Self> {
        let dir = dirs::config_dir().context("this system has no folder for settings")?;
        Ok(Self::new(dir.join("llama-chat-connect")))
    }

    /// Two programs would take the connections from each other, so only one may run. It does as long
    /// as the file lives.
    ///
    /// # Errors
    ///
    /// When another one runs already.
    pub fn lock(&self) -> Result<File> {
        let path = self.dir.join("lock");
        let open = || {
            fs::create_dir_all(&self.dir)?;
            OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
        };
        let file = open().with_context(|| format!("writing {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(file),
            Err(TryLockError::WouldBlock) => bail!(
                "This computer is connected already, by llama-chat-connect or the app llama-chat. \
                 Quit that one first."
            ),
            Err(TryLockError::Error(error)) => {
                Err(error).with_context(|| format!("locking {}", path.display()))
            }
        }
    }

    #[must_use]
    pub fn servers_path(&self) -> PathBuf {
        self.dir.join("servers.json")
    }

    fn login_path(&self) -> PathBuf {
        self.dir.join("login.json")
    }

    /// # Errors
    ///
    /// When the file cannot be written.
    pub fn save_login(&self, login: &Login) -> Result<()> {
        self.write(&self.login_path(), &json!(login))
    }

    /// # Errors
    ///
    /// When there is none, or its file is damaged.
    pub fn login(&self) -> Result<Login> {
        let login = read(&self.login_path())?;
        let login = login.context(
            "This computer is not connected yet. Open the menu Tools in llama-chat, choose \
             \"Connect a computer\", and follow the steps there.",
        )?;
        serde_json::from_value(login)
            .with_context(|| format!("{} is damaged, pair again", self.login_path().display()))
    }

    /// The servers that are not disabled, by their name in llama-chat.
    ///
    /// # Errors
    ///
    /// When the file is wrong, or there are none.
    pub fn servers(&self) -> Result<BTreeMap<String, How>> {
        let servers = self.enabled()?;
        if servers.is_empty() {
            bail!(
                "There are no servers yet. Add one, for example: add blender -- uvx mcp-for-blender"
            );
        }
        Ok(servers)
    }

    /// Like [`Self::servers`], but there can be none.
    ///
    /// # Errors
    ///
    /// When the file is wrong.
    pub fn enabled(&self) -> Result<BTreeMap<String, How>> {
        let entries = self.entries()?.into_iter();
        let enabled = entries.filter(|entry| !entry.is_disabled);
        Ok(enabled.map(|entry| (entry.name, entry.how)).collect())
    }

    /// All servers, also the disabled ones.
    ///
    /// # Errors
    ///
    /// When the file is wrong.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let path = self.servers_path();
        let mut entries: Vec<Entry> = Vec::new();
        for (original, server) in self.known()? {
            let is_disabled = server["disabled"] == true;
            let how = match serde_json::from_value(server) {
                Ok(how) => how,
                // Whatever it is, nobody uses it.
                Err(_) if is_disabled => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        let path = path.display();
                        format!("{path}: {original:?} needs a \"command\" or a \"url\"")
                    });
                }
            };
            let name = plain_name(&original);
            let is_taken = |entry: &Entry| !entry.is_disabled && entry.name == name;
            if !is_disabled && name.is_empty() {
                bail!("{}: {original:?} is not a usable name", path.display());
            }
            if !is_disabled && entries.iter().any(is_taken) {
                bail!("{}: two servers would be called {name:?}", path.display());
            }
            entries.push(Entry {
                name,
                how,
                is_disabled,
            });
        }
        Ok(entries)
    }

    /// Returns whether there was one.
    ///
    /// # Errors
    ///
    /// When the file is wrong or cannot be written.
    pub fn remove(&self, name: &str) -> Result<bool> {
        self.change(|servers| {
            let before = servers.len();
            servers.retain(|original, _| plain_name(original) != name);
            servers.len() < before
        })
    }

    /// Returns whether there is one.
    ///
    /// # Errors
    ///
    /// When the file is wrong or cannot be written.
    pub fn set_disabled(&self, name: &str, is_disabled: bool) -> Result<bool> {
        self.change(|servers| {
            let found = servers.iter_mut();
            let mut found = found.filter(|(original, _)| plain_name(original) == name);
            let Some((_, Value::Object(server))) = found.next() else {
                return false;
            };
            if is_disabled {
                server.insert("disabled".to_owned(), true.into());
            } else {
                server.shift_remove("disabled");
            }
            true
        })
    }

    /// Writes the file if `change` says so, which it returns.
    fn change(&self, change: impl FnOnce(&mut Map<String, Value>) -> bool) -> Result<bool> {
        let path = self.servers_path();
        let mut all = read(&path)?.unwrap_or_else(|| json!({}));
        let mut servers = self.known()?;
        let is_changed = change(&mut servers);
        if is_changed {
            all["mcpServers"] = servers.into();
            self.write(&path, &all)?;
        }
        Ok(is_changed)
    }

    /// Adds or replaces a server, and returns its name.
    ///
    /// # Errors
    ///
    /// When the name cannot be used, or the file cannot be written.
    pub fn add(&self, name: &str, how: &How) -> Result<String> {
        let name = plain_name(name);
        if name.is_empty() {
            bail!("a name needs letters or digits");
        }
        self.change(|servers| {
            servers.insert(name.clone(), json!(how));
            true
        })?;
        Ok(name)
    }

    /// Reads another file of the folder, if it is there.
    ///
    /// # Errors
    ///
    /// When it cannot be read or is no JSON.
    pub fn load(&self, name: &str) -> Result<Option<Value>> {
        read(&self.dir.join(name))
    }

    /// Writes another file of the folder, which only the user can read.
    ///
    /// # Errors
    ///
    /// When it cannot be written.
    pub fn save(&self, name: &str, value: &Value) -> Result<()> {
        self.write(&self.dir.join(name), value)
    }

    fn known(&self) -> Result<Map<String, Value>> {
        let path = self.servers_path();
        match read(&path)?.map(|mut all| all["mcpServers"].take()) {
            None | Some(Value::Null) => Ok(Map::new()),
            Some(Value::Object(servers)) => Ok(servers),
            Some(_) => bail!("{}: \"mcpServers\" is not an object", path.display()),
        }
    }

    /// Only for the user, because both files can have secrets.
    fn write(&self, path: &Path, value: &Value) -> Result<()> {
        let save = || {
            fs::create_dir_all(&self.dir)?;
            let new = path.with_extension("new");
            // Another one would keep its permissions.
            match fs::remove_file(&new) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.open(&new)?;
            file.write_all(format!("{value:#}\n").as_bytes())?;
            file.sync_all()?;
            fs::rename(&new, path)
        };
        save().with_context(|| format!("writing {}", path.display()))
    }
}

/// None if the file does not exist.
fn read(path: &Path) -> Result<Option<Value>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("{} is not valid JSON", path.display()))?;
    if !value.is_object() {
        bail!("{} is not a JSON object", path.display());
    }
    Ok(Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> (tempfile::TempDir, Files) {
        let dir = tempfile::tempdir().unwrap();
        let files = Files::new(dir.path().join("new"));
        (dir, files)
    }

    #[test]
    fn names_are_plain() {
        for (name, plain) in [
            ("blender", "blender"),
            ("Ana's PC.local", "ana-s-pc-local"),
            ("_My__Server_", "my-server"),
            (
                "a-name-that-is-longer-than-it-may-be",
                "a-name-that-is-longe",
            ),
            ("nineteen-characters-x", "nineteen-characters"),
            ("čaj", "aj"),
            ("日本", ""),
        ] {
            assert_eq!(plain_name(name), plain, "{name}");
        }
    }

    #[test]
    fn remembers_the_login_only_for_the_user() {
        let (_dir, files) = files();
        assert!(files.login().is_err());
        let login = Login {
            url: "https://a".into(),
            token: "t".into(),
            name: "pc".into(),
        };
        for _ in 0..2 {
            files.save_login(&login).unwrap();
            assert_eq!(files.login().unwrap(), login);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(files.login_path()).unwrap().permissions();
            assert_eq!(mode.mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn reads_the_format_of_claude_desktop_and_keeps_the_rest() {
        let (_dir, files) = files();
        assert!(files.servers().is_err());
        fs::create_dir_all(&files.dir).unwrap();
        let text = r#"{"theme": "dark", "mcpServers": {
            "Blender": {"command": "uvx", "args": ["mcp-for-blender"], "env": {"A": "b"}},
            "old": {"command": "x", "disabled": true},
            "web": {"type": "http", "url": "http://localhost:1/mcp", "headers": {"X": "y"}}}}"#;
        fs::write(files.servers_path(), text).unwrap();
        let variables = vec![("A".to_owned(), "b".to_owned())];
        let blender = How::command("uvx", &["mcp-for-blender".to_owned()], variables);
        let servers = files.servers().unwrap();
        assert_eq!(servers.keys().collect::<Vec<_>>(), ["blender", "web"]);
        assert_eq!(servers["blender"], blender);

        let added = files.add("New One", &How::address("http://a/mcp".into()));
        assert_eq!(added.unwrap(), "new-one");
        assert_eq!(files.servers().unwrap().len(), 3);
        let text = fs::read_to_string(files.servers_path()).unwrap();
        assert!(
            text.contains("\"theme\": \"dark\"") && text.contains("disabled"),
            "{text}"
        );
    }

    #[test]
    fn disables_and_removes_servers_and_keeps_the_rest() {
        let (_dir, files) = files();
        assert_eq!(files.entries().unwrap(), []);
        fs::create_dir_all(&files.dir).unwrap();
        let text = r#"{"theme": "dark", "mcpServers": {
            "My App": {"command": "x", "note": "mine"}, "web": {"url": "http://a/mcp"}}}"#;
        fs::write(files.servers_path(), text).unwrap();
        assert!(files.set_disabled("my-app", true).unwrap());
        assert!(!files.set_disabled("other", true).unwrap());
        let enabled = files.enabled().unwrap();
        assert_eq!(enabled.keys().collect::<Vec<_>>(), ["web"]);
        let entries = files.entries().unwrap();
        assert!(entries[0].name == "my-app" && entries[0].is_disabled);
        assert!(files.set_disabled("my-app", false).unwrap());
        assert_eq!(files.enabled().unwrap().len(), 2);

        assert!(files.remove("web").unwrap());
        assert!(!files.remove("web").unwrap());
        let text = fs::read_to_string(files.servers_path()).unwrap();
        let all: Value = serde_json::from_str(&text).unwrap();
        let expected = json!({"theme": "dark",
            "mcpServers": {"My App": {"command": "x", "note": "mine"}}});
        assert_eq!(all, expected);
    }

    #[test]
    fn only_one_program_runs() {
        let (_dir, files) = files();
        let lock = files.lock().unwrap();
        let error = files.lock().unwrap_err().to_string();
        assert!(error.contains("connected already"), "{error}");
        drop(lock);
        files.lock().unwrap();
    }

    #[test]
    fn says_what_is_wrong() {
        let (_dir, files) = files();
        fs::create_dir_all(&files.dir).unwrap();
        for (text, expected) in [
            ("{", "not valid JSON"),
            ("[]", "not a JSON object"),
            (r#"{"mcpServers": []}"#, "not an object"),
            (r#"{"mcpServers": {"a": {}}}"#, "\"command\" or a \"url\""),
            (
                r#"{"mcpServers": {"--": {"url": "x"}}}"#,
                "not a usable name",
            ),
            (
                r#"{"mcpServers": {"a_b": {"url": "x"}, "A-B": {"url": "x"}}}"#,
                "two servers",
            ),
            (r#"{"mcpServers": {}}"#, "no servers yet"),
        ] {
            fs::write(files.servers_path(), text).unwrap();
            let error = files.servers().unwrap_err().to_string();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }
}
