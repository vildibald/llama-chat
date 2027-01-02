//! A client for MCP servers over streamable HTTP, or any other transport. See `docs/mcp-client.md`.

use std::{collections::HashMap, time::Duration};

use http::{HeaderName, HeaderValue};
use rmcp::{
    RoleClient, ServiceExt,
    model::{
        CallToolRequestParams, CallToolResult, ClientNotification, CustomNotification, JsonObject,
        Tool,
    },
    service::{ClientInitializeError, RunningService, ServiceError},
    transport::{
        IntoTransport, StreamableHttpClientTransport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use tokio::time::timeout;

pub use rmcp::model;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);
/// Files arrive as base64, for which the 16 MiB of rmcp are too little.
const DEFAULT_MAX_RESPONSE: usize = 64 << 20;

/// How to reach a server.
#[derive(Clone, Debug)]
pub struct Server {
    pub url: String,
    /// Sent with every request, such as `Authorization`.
    pub headers: HashMap<HeaderName, HeaderValue>,
    /// For connecting, for listing the tools and for each call.
    pub timeout: Duration,
    /// The largest answer to accept, in bytes.
    pub max_response: usize,
}

impl Server {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            headers: HashMap::new(),
            timeout: DEFAULT_TIMEOUT,
            max_response: DEFAULT_MAX_RESPONSE,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot connect to the MCP server: {0}")]
    Connect(#[from] Box<ClientInitializeError>),
    #[error("the MCP server did not answer within {0:?}")]
    Timeout(Duration),
    #[error("the request to the MCP server failed: {0}")]
    Request(#[from] ServiceError),
}

impl Error {
    /// What the server gave as the reason, if it works and only refuses this request.
    #[must_use]
    pub fn refusal(&self) -> Option<&str> {
        match self {
            Self::Request(ServiceError::McpError(error)) => Some(&error.message),
            _ => None,
        }
    }
}

/// A connection on which the handshake is done.
#[derive(Debug)]
pub struct Client {
    service: RunningService<RoleClient, ()>,
    timeout: Duration,
}

impl Client {
    /// # Errors
    ///
    /// If the server cannot be reached, refuses the headers or does not speak MCP.
    pub async fn connect(server: Server) -> Result<Self, Error> {
        let config = StreamableHttpClientTransportConfig::with_uri(server.url)
            .custom_headers(server.headers)
            .max_json_response_size(server.max_response)
            .max_sse_event_size(server.max_response);
        Self::over(
            StreamableHttpClientTransport::from_config(config),
            server.timeout,
        )
        .await
    }

    /// Over a transport that is there already, such as a sink and a stream of messages. `limit` is
    /// for the handshake, for listing the tools and for each call.
    ///
    /// # Errors
    ///
    /// If the server does not speak MCP or takes too long.
    pub async fn over<T, E, A>(transport: T, limit: Duration) -> Result<Self, Error>
    where
        T: IntoTransport<RoleClient, E, A>,
        E: std::error::Error + Send + Sync + 'static,
    {
        let service = timeout(limit, ().serve(transport))
            .await
            .map_err(|_| Error::Timeout(limit))?
            .map_err(Box::new)?;
        Ok(Self {
            service,
            timeout: limit,
        })
    }

    /// The tools of all pages.
    ///
    /// # Errors
    ///
    /// If the server fails or takes too long.
    pub async fn tools(&self) -> Result<Vec<Tool>, Error> {
        self.limit(self.service.peer().list_all_tools()).await
    }

    /// Runs a tool. Dropping the future cancels the call on the server, and so does the timeout.
    ///
    /// A tool that ran and failed is no `Err`: its result has `is_error` set, for the model to read.
    ///
    /// # Errors
    ///
    /// If the server fails, does not know the tool or takes too long.
    pub async fn call(
        &self,
        tool: impl Into<String>,
        arguments: JsonObject,
    ) -> Result<CallToolResult, Error> {
        let params = CallToolRequestParams::new(tool.into()).with_arguments(arguments);
        self.limit(self.service.peer().call_tool(params)).await
    }

    /// Whether the server has an experimental capability.
    #[must_use]
    pub fn has_experimental(&self, name: &str) -> bool {
        let info = self.service.peer().peer_info();
        let experimental = info.and_then(|info| info.capabilities.experimental.clone());
        experimental.is_some_and(|all| all.contains_key(name))
    }

    /// Sends a notification that is not a part of MCP. Only for servers that expect it.
    ///
    /// # Errors
    ///
    /// If the server is gone or takes too long.
    pub async fn notify(&self, method: &str) -> Result<(), Error> {
        let notification = CustomNotification::new(method, None);
        let notification = ClientNotification::CustomNotification(notification);
        self.limit(self.service.peer().send_notification(notification))
            .await
    }

    async fn limit<T>(
        &self,
        request: impl Future<Output = Result<T, ServiceError>> + Send,
    ) -> Result<T, Error> {
        timeout(self.timeout, request)
            .await
            .map_err(|_| Error::Timeout(self.timeout))?
            .map_err(Error::Request)
    }
}
