//! What this computer remembers: the login, and the servers in the format that Claude Desktop has.

use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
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
    pub fn command(command: &str, args: &[String], env: Vec<(String, String)>) -> Self {
        Self::Command {
            command: command.to_owned(),
            args: args.to_vec(),
            env: env.into_iter().collect(),
        }
    }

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

/// Makes a name that llama-chat accepts: a-z, 0-9 and -.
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
    pub const fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn servers_path(&self) -> PathBuf {
        self.dir.join("servers.json")
    }

    fn login_path(&self) -> PathBuf {
        self.dir.join("login.json")
    }

    pub fn save_login(&self, login: &Login) -> Result<()> {
        self.write(&self.login_path(), &json!(login))
    }

    pub fn login(&self) -> Result<Login> {
        let login = read(&self.login_path())?;
        let login = login.context(
            "This computer is not connected yet. Open the menu Tools in llama-chat, choose \
             \"Connect a computer\", and follow the steps there.",
        )?;
        serde_json::from_value(login)
            .with_context(|| format!("{} is damaged, pair again", self.login_path().display()))
    }

    /// The servers by their name in llama-chat.
    pub fn servers(&self) -> Result<BTreeMap<String, How>> {
        let path = self.servers_path();
        let mut servers = BTreeMap::new();
        for (original, server) in self.known()? {
            if server["disabled"] == true {
                continue;
            }
            let how = serde_json::from_value(server).with_context(|| {
                let path = path.display();
                format!("{path}: {original:?} needs a \"command\" or a \"url\"")
            })?;
            let name = plain_name(&original);
            if name.is_empty() {
                bail!("{}: {original:?} is not a usable name", path.display());
            }
            if servers.insert(name.clone(), how).is_some() {
                bail!("{}: two servers would be called {name:?}", path.display());
            }
        }
        if servers.is_empty() {
            bail!(
                "There are no servers yet. Add one, for example: add blender -- uvx mcp-for-blender"
            );
        }
        Ok(servers)
    }

    /// Adds or replaces a server, and returns its name.
    pub fn add(&self, name: &str, how: &How) -> Result<String> {
        let name = plain_name(name);
        if name.is_empty() {
            bail!("a name needs letters or digits");
        }
        let path = self.servers_path();
        let mut all = read(&path)?.unwrap_or_else(|| json!({}));
        let mut servers = self.known()?;
        servers.insert(name.clone(), json!(how));
        all["mcpServers"] = servers.into();
        self.write(&path, &all)?;
        Ok(name)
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
