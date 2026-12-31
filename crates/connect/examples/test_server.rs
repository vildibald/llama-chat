//! An MCP server for the tests, which a command starts.

use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt as _,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
        PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::io::stdio,
};
use serde_json::{Map, Value};

#[derive(Clone)]
pub struct TestServer;

impl ServerHandler for TestServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    #[allow(clippy::unused_async_trait_impl, reason = "the trait wants a future")]
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = ["echo", "large", "end"];
        let tools = tools.map(|name| Tool::new(name, "A test", Map::new()));
        Ok(ListToolsResult::with_all_items(tools.into()))
    }

    #[allow(clippy::unused_async_trait_impl, reason = "the trait wants a future")]
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let text = match request.name.as_ref() {
            // With what the command was started with.
            "echo" => {
                let arguments = Value::from(request.arguments.unwrap_or_default());
                let started: Vec<_> = std::env::args().skip(1).collect();
                let variable = std::env::var("TEST_VARIABLE").unwrap_or_default();
                format!("{arguments} {} {variable}", started.join(" "))
            }
            "large" => "x".repeat(17 << 20),
            "end" => std::process::exit(1),
            _ => return Err(ErrorData::invalid_params("unknown tool", None)),
        };
        Ok(CallToolResult::success(vec![ContentBlock::text(text)]).into())
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    TestServer.serve(stdio()).await?.waiting().await?;
    if let Ok(path) = std::env::var("TEST_ENDED") {
        // The test can be over, and its folder gone.
        let _ = std::fs::write(path, "");
    }
    Ok(())
}
