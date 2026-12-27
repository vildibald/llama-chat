//! Configuration: the YAML file, its model and validation.

mod secret;
mod yaml;

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

pub use secret::Secret;
pub use yaml::load;

const MIN_SECRET_BYTES: usize = 32;

/// The whole configuration, in the shape of the YAML file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub server: Server,
    #[serde(default)]
    pub database: Database,
    pub security: Security,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Server {
    pub listen: SocketAddr,
    pub log_format: LogFormat,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            // 8080 is the port of llama-lb, which often runs on the same machine.
            listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 8090)),
            log_format: LogFormat::Json,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    Json,
    Pretty,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Database {
    pub path: PathBuf,
}

impl Default for Database {
    fn default() -> Self {
        Self {
            path: "/data/llama-chat.sqlite".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Security {
    /// At least 32 random bytes, base64. Encrypts API keys at rest.
    pub secret: Secret,
}

impl Config {
    /// Every problem found, as messages for the operator. Empty when the config is usable.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        match STANDARD.decode(self.security.secret.expose()) {
            Err(_) => out.push("security.secret: not valid base64".to_owned()),
            Ok(bytes) if bytes.len() < MIN_SECRET_BYTES => out.push(format!(
                "security.secret: needs at least {MIN_SECRET_BYTES} bytes, has {}",
                bytes.len()
            )),
            Ok(_) => {}
        }
        // SQLite would open a temporary database, which is gone after a restart.
        if self.database.path.as_os_str().is_empty() {
            out.push("database.path: must not be empty".to_owned());
        }
        out
    }
}
