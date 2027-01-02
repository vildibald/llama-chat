//! The MCP server inside of the app. llama-chat reaches it like those that the user has added.

use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use llama_chat_connect::relay::Start;
use rmcp::{
    ErrorData, RoleServer, ServerHandler, ServiceExt as _,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, CustomNotification,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::{NotificationContext, RequestContext},
};
use serde_json::Map;

use super::{
    Control,
    action::{self, Action},
};

const TOOL: &str = "computer";
/// Tells llama-chat that the model has to see the pictures, and that the user allows a whole answer.
/// Both are also in crates/chat-bff/src/mcp.rs.
const CAPABILITY: &str = "llama-chat/desktop";
const ANSWER_ENDED: &str = "notifications/llama-chat/answer_ended";
const SCREEN: &str = "This is the screen now. The golden border and the button Stop on it belong to \
                      the user, so leave them alone.";

#[derive(Clone)]
struct Server(Arc<Control>);

/// For the relay, which starts it with each connection.
pub fn start(control: Arc<Control>) -> Start {
    Arc::new(move |connection| {
        let control = Arc::clone(&control);
        tauri::async_runtime::spawn(async move {
            if let Ok(server) = Server(Arc::clone(&control)).serve(connection).await {
                let _ = server.waiting().await;
            }
            control.finish().await;
        });
    })
}

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder().enable_tools().build();
        capabilities.experimental = Some([(CAPABILITY.to_owned(), Map::new())].into());
        ServerConfig::new(capabilities)
    }

    #[allow(clippy::unused_async_trait_impl, reason = "the trait wants a future")]
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tool = Tool::new(TOOL, action::DESCRIPTION, action::schema());
        Ok(ListToolsResult::with_all_items(vec![tool]))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if request.name != TOOL {
            return Err(ErrorData::invalid_params("unknown tool", None));
        }
        let action = Action::read(&request.arguments.unwrap_or_default());
        let done = match action {
            Ok(action) => self.0.run(action, context.ct).await,
            Err(error) => Err(error),
        };
        let result = match done {
            Ok(picture) => CallToolResult::success(vec![
                ContentBlock::text(SCREEN),
                ContentBlock::image(STANDARD.encode(picture), "image/jpeg"),
            ]),
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error)]),
        };
        Ok(result.into())
    }

    async fn on_custom_notification(
        &self,
        notification: CustomNotification,
        _: NotificationContext<RoleServer>,
    ) {
        if notification.method == ANSWER_ENDED {
            self.0.finish().await;
        }
    }
}
