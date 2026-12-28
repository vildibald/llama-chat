//! The client against a server without sessions, as llama-lb has one.

#![allow(
    clippy::significant_drop_tightening,
    reason = "a client that lives until the end of its test holds up nothing"
)]

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header::AUTHORIZATION},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use mcp_client::{Client, Error, Server};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    model::{
        CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, JsonObject,
        ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    },
    service::RequestContext,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
    },
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::Notify, time::timeout};

const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Seen {
    started: Notify,
    cancelled: Notify,
    /// Of all requests and responses.
    session_ids: Mutex<usize>,
}

#[derive(Clone)]
struct Tools(Arc<Seen>);

impl ServerHandler for Tools {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    /// Two pages with a tool each.
    #[allow(clippy::unused_async_trait_impl, reason = "the trait wants a future")]
    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let second = request.and_then(|request| request.cursor).is_some();
        let name = if second { "wait" } else { "echo" };
        let tool = Tool::new(name, "A test", object(json!({"type": "object"})));
        let mut page = ListToolsResult::with_all_items(vec![tool]);
        page.next_cursor = (!second).then(|| "2".to_owned());
        Ok(page)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let result = match request.name.as_ref() {
            "echo" => {
                let arguments = Value::from(request.arguments.unwrap_or_default());
                CallToolResult::success(vec![ContentBlock::text(arguments.to_string())])
            }
            "large" => CallToolResult::success(vec![ContentBlock::text("x".repeat(100_000))]),
            "fail" => CallToolResult::error(vec![ContentBlock::text("no such file")]),
            "wait" => {
                self.0.started.notify_one();
                context.ct.cancelled().await;
                self.0.cancelled.notify_one();
                CallToolResult::success(vec![])
            }
            _ => return Err(ErrorData::invalid_params("unknown tool", None)),
        };
        Ok(result.into())
    }
}

fn object(value: Value) -> JsonObject {
    serde_json::from_value(value).expect("an object")
}

async fn check(State(seen): State<Arc<Seen>>, request: Request, next: Next) -> Response {
    let authorized = request
        .headers()
        .get(AUTHORIZATION)
        .is_some_and(|value| value == "Bearer secret");
    if !authorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let sent = request.headers().contains_key("mcp-session-id");
    let response = next.run(request).await;
    let received = response.headers().contains_key("mcp-session-id");
    *seen.session_ids.lock().expect("not poisoned") += usize::from(sent) + usize::from(received);
    response
}

async fn start(json_response: bool) -> (Server, Arc<Seen>) {
    let seen = Arc::new(Seen::default());
    let tools = Tools(Arc::clone(&seen));
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(json_response)
        // The server notices a closed connection when it writes.
        .with_sse_keep_alive(Some(Duration::from_millis(100)));
    let service = StreamableHttpService::new(
        move || Ok(tools.clone()),
        Arc::new(NeverSessionManager::default()),
        config,
    );
    let router = Router::new()
        .route_service("/mcp", service)
        .layer(middleware::from_fn_with_state(Arc::clone(&seen), check));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = listener.local_addr().expect("an address");
    tokio::spawn(async move { axum::serve(listener, router).await });

    let mut server = Server::new(format!("http://{address}/mcp"));
    server
        .headers
        .insert(AUTHORIZATION, HeaderValue::from_static("Bearer secret"));
    (server, seen)
}

#[tokio::test]
async fn lists_and_calls_tools_without_a_session() -> anyhow::Result<()> {
    for json_response in [false, true] {
        let (server, seen) = start(json_response).await;
        let client = Client::connect(server).await?;

        let names: Vec<_> = client.tools().await?.into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["echo", "wait"]);

        let result = client.call("echo", object(json!({"text": "čaj"}))).await?;
        assert_ne!(result.is_error, Some(true));
        let text = result.content[0].as_text().expect("text");
        assert_eq!(text.text, r#"{"text":"čaj"}"#);

        assert_eq!(*seen.session_ids.lock().expect("not poisoned"), 0);
    }
    Ok(())
}

#[tokio::test]
async fn tells_failed_tools_from_failed_requests() -> anyhow::Result<()> {
    let (server, _) = start(false).await;
    let client = Client::connect(server).await?;

    let result = client.call("fail", JsonObject::new()).await?;
    assert_eq!(result.is_error, Some(true));

    let error = client.call("missing", JsonObject::new()).await;
    assert!(matches!(error, Err(Error::Request(_))), "{error:?}");
    Ok(())
}

#[tokio::test]
async fn reports_a_wrong_key() {
    let (mut server, _) = start(false).await;
    server
        .headers
        .insert(AUTHORIZATION, HeaderValue::from_static("Bearer wrong"));
    let error = Client::connect(server).await;
    assert!(matches!(error, Err(Error::Connect(_))), "{error:?}");
}

/// They can contain a key, which must not reach another server.
#[tokio::test]
async fn headers_do_not_follow_a_redirect_to_another_server() -> anyhow::Result<()> {
    let asked = Arc::new(Mutex::new(0));
    let other = Router::new().fallback({
        let asked = Arc::clone(&asked);
        move || async move {
            *asked.lock().unwrap() += 1;
            StatusCode::NOT_FOUND
        }
    });
    let serve = async |app: Router| {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/mcp", listener.local_addr()?);
        tokio::spawn(async { axum::serve(listener, app).await });
        anyhow::Ok(url)
    };
    let target = serve(other).await?;
    for status in [StatusCode::FOUND, StatusCode::TEMPORARY_REDIRECT] {
        let to = [("location", target.clone())];
        let first = Router::new().fallback(move || async move { (status, to) });
        let mut server = Server::new(serve(first).await?);
        let key = HeaderValue::from_static("secret");
        server.headers.insert("x-api-key".parse()?, key);
        assert!(Client::connect(server).await.is_err());
    }
    assert_eq!(*asked.lock().unwrap(), 0);
    Ok(())
}

#[tokio::test]
async fn refuses_too_large_answers() -> anyhow::Result<()> {
    for json_response in [false, true] {
        let (mut server, _) = start(json_response).await;
        server.timeout = PATIENCE;
        let client = Client::connect(server.clone()).await?;
        client.call("large", JsonObject::new()).await?;

        server.max_response = 50_000;
        let client = Client::connect(server).await?;
        let error = client.call("large", JsonObject::new()).await;
        assert!(matches!(error, Err(Error::Request(_))), "{error:?}");
    }
    Ok(())
}

#[tokio::test]
async fn dropping_a_call_cancels_it_on_the_server() -> anyhow::Result<()> {
    for json_response in [false, true] {
        let (server, seen) = start(json_response).await;
        let client = Client::connect(server).await?;
        tokio::select! {
            result = client.call("wait", JsonObject::new()) => panic!("not cancelled: {result:?}"),
            () = seen.started.notified() => {}
        }
        timeout(PATIENCE, seen.cancelled.notified()).await?;
        // The connection still works.
        client.call("echo", JsonObject::new()).await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_timeout_cancels_the_call_on_the_server() -> anyhow::Result<()> {
    let (mut server, seen) = start(false).await;
    server.timeout = Duration::from_secs(1);
    let client = Client::connect(server).await?;
    let error = client.call("wait", JsonObject::new()).await;
    assert!(matches!(error, Err(Error::Timeout(_))), "{error:?}");
    timeout(PATIENCE, seen.cancelled.notified()).await?;
    Ok(())
}
