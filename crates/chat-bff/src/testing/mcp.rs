//! An MCP server without sessions, whose tools the tests choose.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header::AUTHORIZATION},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};
use serde_json::{Map, Value, json};

use crate::config::{McpServer, Secret};

pub struct McpMock {
    pub config: McpServer,
    inner: Arc<Mutex<Inner>>,
}

#[derive(Default)]
pub struct Inner {
    pub tools: Vec<&'static str>,
    /// Answers nothing but errors.
    pub is_down: bool,
    /// The names and arguments.
    pub calls: Vec<(String, Value)>,
}

#[derive(Clone)]
struct Handler(Arc<Mutex<Inner>>);

impl McpMock {
    pub async fn start(tools: &[&'static str]) -> Self {
        let inner = Arc::new(Mutex::new(Inner {
            tools: tools.into(),
            ..Inner::default()
        }));
        let handler = Handler(Arc::clone(&inner));
        let service = StreamableHttpService::new(
            move || Ok(handler.clone()),
            Arc::new(NeverSessionManager::default()),
            StreamableHttpServerConfig::default().with_legacy_session_mode(false),
        );
        let router = Router::new()
            .route_service("/mcp", service)
            .layer(middleware::from_fn_with_state(Arc::clone(&inner), check));
        let key = Secret::new("Bearer mcp-key");
        Self {
            config: McpServer {
                url: super::spawn(router).await + "/mcp",
                headers: BTreeMap::from([("Authorization".to_owned(), key)]),
                timeout_secs: 1,
                enabled: true,
            },
            inner,
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }
}

async fn check(State(inner): State<Arc<Mutex<Inner>>>, request: Request, next: Next) -> Response {
    let key = request.headers().get(AUTHORIZATION);
    if key.is_none_or(|key| key != "Bearer mcp-key") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if inner.lock().unwrap().is_down {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    next.run(request).await
}

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    #[allow(clippy::unused_async_trait_impl, reason = "the trait wants a future")]
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let schema: Map<String, Value> = serde_json::from_value(json!({
            "type": "object", "properties": {"n": {"$ref": "#/$defs/N"}},
            "$defs": {"N": {"type": "integer"}},
        }))
        .unwrap();
        let tools = self.0.lock().unwrap().tools.clone().into_iter();
        let tools = tools.map(|name| Tool::new(name, format!("does {name}"), schema.clone()));
        Ok(ListToolsResult::with_all_items(tools.collect()))
    }

    /// `picture` and `page` return files, `fail` and `refuse` fail, `sleep` takes too long, and all
    /// others return their name.
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let name = request.name.into_owned();
        let call = (name.clone(), request.arguments.unwrap_or_default().into());
        self.0.lock().unwrap().calls.push(call);
        let result = match name.as_str() {
            "picture" => CallToolResult::success(vec![
                ContentBlock::text("Drawn."),
                ContentBlock::image("QUJD", "image/png"),
            ]),
            "page" => {
                let page = json!({"type": "resource", "resource":
                    {"uri": "file:///My%20page.html", "mimeType": "text/html", "blob": "PGI+"}});
                CallToolResult::success(vec![serde_json::from_value(page).unwrap()])
            }
            "fail" => CallToolResult::error(vec![ContentBlock::text("it broke")]),
            "refuse" => return Err(ErrorData::invalid_params("n is missing", None)),
            "sleep" => std::future::pending().await,
            _ => CallToolResult::success(vec![ContentBlock::text(format!("{name} ran"))]),
        };
        Ok(result.into())
    }
}
