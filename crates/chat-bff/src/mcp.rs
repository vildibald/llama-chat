//! Offers the tools of the configured MCP servers, see docs/tools.md.

mod output;
mod schema;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt::Write as _,
    pin::Pin,
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

use anyhow::{Context, Result};
use axum::http::{HeaderName, HeaderValue};
use mcp_client::{Client, Error, model};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tokio::{sync::Notify, time::sleep};
use tokio_util::sync::{CancellationToken, DropGuard};

use crate::{
    config::McpServer,
    documents,
    tools::{Call, Output, Server, Tool, Tools},
};

/// Between attempts to connect. Doubles until the longest.
const FIRST_WAIT: Duration = Duration::from_millis(if cfg!(test) { 10 } else { 1000 });
const LONGEST_WAIT: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 60_000 });
/// Between looks at the tools of a server. They can change, and the server can be gone.
pub const REFRESH: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 60_000 });
/// The limit of `OpenAI`, which some engines have as well.
const MAX_NAME: usize = 64;
/// The experimental capability of a server that controls a desktop, and what it hears after an
/// answer that has used it. The desktop app has both, see desktop/src/control.
pub const DESKTOP: &str = "llama-chat/desktop";
pub const ANSWER_ENDED: &str = "notifications/llama-chat/answer_ended";

pub struct McpTools {
    /// By name.
    servers: Vec<Arc<Connection>>,
    /// Ends the tasks that keep the connections.
    _stop: DropGuard,
}

struct Connection {
    name: String,
    server: mcp_client::Server,
    online: RwLock<Option<Online>>,
    /// A call has failed in a way that makes a new look necessary.
    doubt: Notify,
}

type Called<'a> = Pin<Box<dyn Future<Output = Result<model::CallToolResult, Error>> + Send + 'a>>;

type Told<'a> = Pin<Box<dyn Future<Output = Result<(), Error>> + Send + 'a>>;

/// What is left of a [`Client`] when only calls matter.
trait Caller: Send + Sync {
    fn call(&self, tool: String, arguments: Map<String, Value>) -> Called<'_>;

    fn notify(&self, method: &'static str) -> Told<'_>;
}

impl Caller for Client {
    fn call(&self, tool: String, arguments: Map<String, Value>) -> Called<'_> {
        Box::pin(self.call(tool, arguments))
    }

    fn notify(&self, method: &'static str) -> Told<'_> {
        Box::pin(self.notify(method))
    }
}

#[derive(Clone)]
pub struct Online {
    client: Arc<dyn Caller>,
    pub tools: Vec<Found>,
    /// It controls the desktop of a computer, so the model has to see its pictures.
    pub is_desktop: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub tool: Tool,
    /// The name at the server.
    original: String,
}

impl Online {
    /// With the current tools of a server.
    pub async fn look(server: &str, client: &Arc<Client>) -> Result<Self, Error> {
        Ok(Self {
            client: Arc::<Client>::clone(client),
            tools: named(server, client.tools().await?),
            is_desktop: client.has_experimental(DESKTOP),
        })
    }

    pub fn find(&self, name: &str) -> Option<&Found> {
        self.tools.iter().find(|found| found.tool.name == name)
    }

    /// Runs a tool. `doubt` hears about it if the server does not seem to work any more.
    pub async fn call(
        &self,
        found: &Found,
        arguments: Map<String, Value>,
        doubt: &Notify,
    ) -> Output {
        let called = self.client.call(found.original.clone(), arguments).await;
        read(&found.tool.name, called, self.is_desktop, doubt)
    }

    /// Tells a server that controls a desktop that the model is done with it.
    pub async fn end_answer(&self) -> Result<(), Error> {
        self.client.notify(ANSWER_ENDED).await
    }
}

impl McpTools {
    /// Connects in the background, so that a server that is down holds nothing up.
    pub fn start(config: &BTreeMap<String, McpServer>, stop: &CancellationToken) -> Result<Self> {
        let stop = stop.child_token();
        let mut servers = Vec::new();
        for (name, server) in config.iter().filter(|(_, server)| server.enabled) {
            let connection = Arc::new(Connection::new(name, server)?);
            let task = Arc::clone(&connection).keep();
            tokio::spawn(stop.clone().run_until_cancelled_owned(task));
            servers.push(connection);
        }
        Ok(Self {
            servers,
            _stop: stop.drop_guard(),
        })
    }
}

impl Tools for McpTools {
    fn servers(&self) -> Vec<Server> {
        let servers = self.servers.iter().map(|connection| {
            let online = connection.online();
            Server {
                name: connection.name.clone(),
                online: online.is_some(),
                tools: online
                    .into_iter()
                    .flat_map(|online| online.tools.into_iter().map(|found| found.tool))
                    .filter_map(documents::for_models)
                    .collect(),
            }
        });
        servers.collect()
    }

    fn has(&self, name: &str) -> bool {
        let mut online = self
            .servers
            .iter()
            .filter_map(|connection| connection.online());
        online.any(|online| online.find(name).is_some())
    }

    fn call<'a>(&'a self, name: &'a str, arguments: Map<String, Value>) -> Call<'a> {
        Box::pin(async move {
            for connection in &self.servers {
                let Some(online) = connection.online() else {
                    continue;
                };
                if let Some(found) = online.find(name) {
                    return online.call(found, arguments, &connection.doubt).await;
                }
            }
            Output::error("The server of this tool cannot be reached at the moment.")
        })
    }
}

impl Connection {
    fn new(name: &str, config: &McpServer) -> Result<Self> {
        let mut server = mcp_client::Server::new(&config.url);
        server.timeout = Duration::from_secs(config.timeout_secs.into());
        for (header, value) in &config.headers {
            let context = || format!("the header {header} of the MCP server {name}");
            let header = HeaderName::from_bytes(header.as_bytes()).with_context(context)?;
            let mut value = HeaderValue::from_str(value.expose()).with_context(context)?;
            // Keeps it out of logs.
            value.set_sensitive(true);
            server.headers.insert(header, value);
        }
        Ok(Self {
            name: name.to_owned(),
            server,
            online: RwLock::default(),
            doubt: Notify::new(),
        })
    }

    fn online(&self) -> Option<Online> {
        let online = self.online.read().unwrap_or_else(PoisonError::into_inner);
        online.clone()
    }

    fn set(&self, online: Option<Online>) {
        *self.online.write().unwrap_or_else(PoisonError::into_inner) = online;
    }

    /// Keeps the connection and the list of tools up to date, without an end.
    async fn keep(self: Arc<Self>) {
        let name = &self.name;
        let mut wait = FIRST_WAIT;
        // Only changes are worth a line in the log.
        let mut is_known = false;
        loop {
            let error = match self.connect().await {
                Ok(client) => {
                    (wait, is_known) = (FIRST_WAIT, false);
                    self.watch(&client).await
                }
                Err(error) => error,
            };
            self.set(None);
            if is_known {
                tracing::debug!("still no tools from the MCP server {name}: {error}");
            } else {
                tracing::warn!("no tools from the MCP server {name}: {error}");
            }
            is_known = true;
            sleep(wait).await;
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }

    async fn connect(&self) -> Result<Arc<Client>, Error> {
        let client = Arc::new(Client::connect(self.server.clone()).await?);
        let tools = self.look(&client).await?;
        tracing::info!("the MCP server {} has {tools} tools", self.name);
        Ok(client)
    }

    /// Returns when the server is gone.
    async fn watch(&self, client: &Arc<Client>) -> Error {
        loop {
            tokio::select! {
                () = sleep(REFRESH) => {}
                () = self.doubt.notified() => {}
            }
            if let Err(error) = self.look(client).await {
                return error;
            }
        }
    }

    /// Asks for the tools, and returns how many there are.
    async fn look(&self, client: &Arc<Client>) -> Result<usize, Error> {
        let online = Online::look(&self.name, client).await?;
        let count = online.tools.len();
        self.set(Some(online));
        Ok(count)
    }
}

fn read(
    tool: &str,
    called: Result<model::CallToolResult, Error>,
    is_seen: bool,
    doubt: &Notify,
) -> Output {
    let error = match called {
        Ok(result) => return output::read(result, is_seen),
        Err(error) => error,
    };
    if let Some(reason) = error.refusal() {
        return Output::error(format!("The tool did not accept the call: {reason}"));
    }
    // Details can contain addresses, which are not for the user.
    tracing::warn!("the tool {tool} failed: {error}");
    doubt.notify_one();
    Output::error(match error {
        Error::Timeout(limit) => {
            format!("The tool took longer than {limit:?} and was cancelled.")
        }
        _ => "The server of this tool does not work at the moment.".to_owned(),
    })
}

/// Gives the tools of a server names that every engine accepts.
fn named(server: &str, mut tools: Vec<model::Tool>) -> Vec<Found> {
    let plain = |original: &str| {
        let is_allowed = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        let original = original
            .chars()
            .map(|c| if is_allowed(&c) { c } else { '_' });
        format!("{server}__{}", original.collect::<String>())
    };
    // The same tool twice, for example on two pages.
    let mut seen = HashSet::new();
    tools.retain(|tool| seen.insert(tool.name.clone()));
    let mut uses: HashMap<String, usize> = HashMap::new();
    for tool in &tools {
        *uses.entry(plain(&tool.name)).or_default() += 1;
    }
    let mut found: Vec<Found> = Vec::new();
    for tool in tools {
        let original = tool.name.into_owned();
        let mut name = plain(&original);
        if name.len() > MAX_NAME || uses[&name] > 1 {
            let hash = Sha256::digest(&original);
            name.truncate(MAX_NAME - 9);
            name.push('_');
            for byte in &hash[..4] {
                let _ = write!(name, "{byte:02x}");
            }
        }
        let schema = Value::Object((*tool.input_schema).clone());
        found.push(Found {
            tool: Tool {
                name,
                description: match (tool.description, tool.title) {
                    (Some(description), _) => description.into_owned(),
                    (None, title) => title.unwrap_or_default(),
                },
                title: original.clone(),
                parameters: schema::simplify(&schema),
            },
            original,
        });
    }
    found
}

#[cfg(test)]
mod tests;
