//! Configuration: the YAML file, its model and validation.

mod secret;
mod yaml;

use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use axum::http::{HeaderName, HeaderValue};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use url::{Host, Url};

use crate::{documents, media, memory, skills, web_search};

pub use secret::Secret;
pub use yaml::load;

const MIN_SECRET_BYTES: usize = 32;
const MAX_MCP_NAME: usize = 20;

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
    /// The servers whose tools the models may call, by name.
    #[serde(default)]
    pub mcp_servers: BTreeMap<String, McpServer>,
    #[serde(default)]
    pub computers: Computers,
    #[serde(default)]
    pub skills: Skills,
    #[serde(default)]
    pub memory: Memory,
    #[serde(default)]
    pub web: Web,
    #[serde(default)]
    pub limits: Limits,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpServer {
    pub url: String,
    /// Sent with every request, such as `Authorization`.
    #[serde(default)]
    pub headers: BTreeMap<String, Secret>,
    /// For connecting and for each call.
    #[serde(default = "default_mcp_timeout")]
    pub timeout_secs: u32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

const fn default_mcp_timeout() -> u32 {
    60
}

const fn default_true() -> bool {
    true
}

/// Lets users connect the MCP servers on their own computers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Computers {
    pub enabled: bool,
    /// For connecting, which can include a download, and for each call.
    pub timeout_secs: u32,
}

impl Default for Computers {
    fn default() -> Self {
        Self {
            enabled: false,
            timeout_secs: 300,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Skills {
    /// A folder with a folder for each skill.
    pub path: Option<PathBuf>,
    /// Those for Office documents.
    pub built_in: bool,
}

impl Default for Skills {
    fn default() -> Self {
        Self {
            path: None,
            built_in: true,
        }
    }
}

/// Lets models search the web and read pages, if there is a search service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Web {
    /// Empty: none, so that a variable can switch it off.
    pub searxng_url: String,
    /// The same.
    pub exa_api_key: Option<Secret>,
    pub exa_url: String,
    /// Lets the browser of the user ask Exa, without a key.
    #[serde(deserialize_with = "flag")]
    pub exa_in_browser: bool,
    pub exa_browser_url: String,
    /// Hosts with their port whose pages can be read although they are not public.
    pub private_hosts: Vec<String>,
}

/// A variable is always text.
fn flag<'de, D: Deserializer<'de>>(input: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Flag {
        Set(bool),
        Text(String),
    }
    match Flag::deserialize(input)? {
        Flag::Set(is_on) => Ok(is_on),
        Flag::Text(text) => match text.as_str() {
            "true" => Ok(true),
            "false" | "" => Ok(false),
            _ => Err(D::Error::custom("must be true or false")),
        },
    }
}

impl Default for Web {
    fn default() -> Self {
        Self {
            searxng_url: String::new(),
            exa_api_key: None,
            exa_url: "https://api.exa.ai".to_owned(),
            exa_in_browser: false,
            exa_browser_url: "https://mcp.exa.ai/mcp".to_owned(),
            private_hosts: Vec::new(),
        }
    }
}

impl Web {
    #[must_use]
    pub fn searxng(&self) -> Option<&str> {
        Some(self.searxng_url.as_str()).filter(|url| !url.is_empty())
    }

    #[must_use]
    pub fn exa(&self) -> Option<&Secret> {
        let key = self.exa_api_key.as_ref();
        key.filter(|key| !key.expose().is_empty())
    }

    #[must_use]
    pub fn is_on(&self) -> bool {
        self.searxng().is_some() || self.exa().is_some() || self.exa_in_browser
    }

    fn problems(&self, out: &mut Vec<String>) {
        if let Some(url) = self.searxng() {
            check_http("web.searxng_url", url, out);
        }
        if let Some(key) = self.exa() {
            // The key goes there.
            check_secure("web.exa_url", &self.exa_url, out);
            if HeaderValue::from_str(key.expose()).is_err() {
                out.push("web.exa_api_key: not a valid value".to_owned());
            }
        }
        if self.exa_in_browser {
            check_secure("web.exa_browser_url", &self.exa_browser_url, out);
        }
        for host in &self.private_hosts {
            let is_host = Url::parse(&format!("http://{host}/")).is_ok_and(|url| {
                url.path() == "/" && url.username().is_empty() && url.query().is_none()
            });
            let port = host.rsplit_once(':').map(|(_, port)| port.parse::<u16>());
            if !is_host || !matches!(port, Some(Ok(_))) {
                out.push(format!(
                    "web.private_hosts: {host:?} must be a host with its port, such as wiki.lan:443"
                ));
            }
        }
    }
}

/// Notes about users, and the search in their earlier conversations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Memory {
    pub enabled: bool,
}

impl Default for Memory {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// For pictures, videos and files, in MiB. 0: no limit.
    pub storage_mb_per_user: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            storage_mb_per_user: 5 * 1024,
        }
    }
}

/// Whether the names of tools can begin with it.
#[must_use]
pub fn is_mcp_name(name: &str) -> bool {
    let is_allowed = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
    (1..=MAX_MCP_NAME).contains(&name.len()) && name.bytes().all(is_allowed)
}

impl McpServer {
    fn problems(&self, name: &str, out: &mut Vec<String>) {
        let field = format!("mcp_servers.{name}");
        // The names of tools begin with it. Without `_`, its end is always clear.
        if !is_mcp_name(name) {
            out.push(format!(
                "{field}: a name has 1 to {MAX_MCP_NAME} characters: a-z, 0-9 and -"
            ));
        }
        if [
            media::SERVER,
            skills::SERVER,
            documents::SERVER,
            memory::SERVER,
            web_search::SERVER,
        ]
        .contains(&name)
        {
            out.push(format!(
                "{field}: this name belongs to the built-in tools, choose another"
            ));
        }
        check_http(&format!("{field}.url"), &self.url, out);
        if self.timeout_secs == 0 {
            out.push(format!("{field}.timeout_secs: must be at least 1"));
        }
        for (header, value) in &self.headers {
            if HeaderName::from_bytes(header.as_bytes()).is_err() {
                out.push(format!("{field}.headers: {header:?} is not a valid name"));
            } else if HeaderValue::from_str(value.expose()).is_err() {
                out.push(format!("{field}.headers.{header}: not a valid value"));
            }
        }
    }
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
        check_http("llama_lb.url", &self.llama_lb.url, &mut out);
        for (name, server) in &self.mcp_servers {
            server.problems(name, &mut out);
        }
        self.web.problems(&mut out);
        if self.computers.timeout_secs == 0 {
            out.push("computers.timeout_secs: must be at least 1".to_owned());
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

fn check_http(field: &str, value: &str, out: &mut Vec<String>) {
    match Url::parse(value) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => {}
        Ok(_) => out.push(format!("{field}: must be an http or https URL")),
        Err(error) => out.push(format!("{field}: {error}")),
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
