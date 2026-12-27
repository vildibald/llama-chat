//! Configuration: the YAML file, its model and validation.

mod secret;
mod yaml;

use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use url::{Host, Url};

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
    pub llama_lb: LlamaLb,
    /// Unset: users log in with their password of llama-lb.
    #[serde(default)]
    pub oidc: Option<Oidc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Server {
    pub listen: SocketAddr,
    /// The address in the browser. Only single sign-on needs it.
    pub public_url: Option<String>,
    pub log_format: LogFormat,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            // llama-lb has 8080 and its Rauthy 8090, and both often run on the same machine.
            listen: SocketAddr::from((Ipv4Addr::UNSPECIFIED, 8070)),
            public_url: None,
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
    /// How long a login lasts.
    #[serde(default = "default_session_hours")]
    pub session_hours: u32,
}

const fn default_session_hours() -> u32 {
    12
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LlamaLb {
    pub url: String,
}

/// Single sign-on, at the same provider as llama-lb.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Oidc {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: Secret,
    /// What the login button says.
    #[serde(default = "default_oidc_name")]
    pub name: String,
}

fn default_oidc_name() -> String {
    "Single sign-on".to_owned()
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
        if self.security.session_hours == 0 {
            out.push("security.session_hours: must be at least 1".to_owned());
        }
        match Url::parse(&self.llama_lb.url) {
            Ok(url) if matches!(url.scheme(), "http" | "https") => {}
            Ok(_) => out.push("llama_lb.url: must be an http or https URL".to_owned()),
            Err(error) => out.push(format!("llama_lb.url: {error}")),
        }
        if let Some(url) = &self.server.public_url {
            // Browsers keep the cookie of the session only then.
            check_secure("server.public_url", url, &mut out);
            if Url::parse(url).is_ok_and(|url| url.path() != "/" || url.query().is_some()) {
                out.push("server.public_url: must not have a path".to_owned());
            }
        }
        if let Some(oidc) = &self.oidc {
            // Without TLS, anyone on the way could log in as anyone.
            check_secure("oidc.issuer", &oidc.issuer, &mut out);
            if self.server.public_url.is_none() {
                out.push(
                    "server.public_url: needed for oidc, which sends users back there".to_owned(),
                );
            }
            for (field, value) in [
                ("client_id", oidc.client_id.as_str()),
                ("client_secret", oidc.client_secret.expose()),
            ] {
                if value.is_empty() {
                    out.push(format!("oidc.{field}: must not be empty"));
                }
            }
        }
        out
    }
}

fn check_secure(field: &str, value: &str, out: &mut Vec<String>) {
    match Url::parse(value) {
        Ok(url) if url.scheme() == "https" => {}
        Ok(url) if url.scheme() == "http" && is_loopback(&url) => {}
        Ok(_) => out.push(format!(
            "{field}: must be an https URL, except on this machine"
        )),
        Err(error) => out.push(format!("{field}: {error}")),
    }
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}
