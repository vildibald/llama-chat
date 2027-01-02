//! The program against a stand-in for llama-chat.

#![allow(
    clippy::significant_drop_tightening,
    reason = "connections that live until the end of their test hold up nothing"
)]

#[allow(dead_code, reason = "the test has another main")]
#[path = "../examples/test_server.rs"]
mod test_server;

use test_server::TestServer;

use std::{
    path::PathBuf,
    process::{Output, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use futures_util::{SinkExt, StreamExt};
use llama_chat_connect::{
    files::Login,
    relay::{Relay, Source, Start},
};
use mcp_client::{Client, model::JsonObject};
use rmcp::ServiceExt as _;
use rmcp::transport::streamable_http_server::{
    StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::{
    net::TcpListener,
    process::{Child, Command},
    sync::{Mutex as AsyncMutex, mpsc},
    time::{sleep, timeout},
};

const PATIENCE: Duration = Duration::from_secs(20);

struct Chat {
    connected: mpsc::Sender<(String, Client)>,
    /// What the next connections get.
    refusal: Mutex<Option<StatusCode>>,
}

struct Setup {
    chat: Arc<Chat>,
    connections: AsyncMutex<mpsc::Receiver<(String, Client)>>,
    url: String,
    dir: TempDir,
}

async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async { axum::serve(listener, router).await });
    url
}

async fn pair(headers: HeaderMap, Json(body): Json<Value>) -> Response {
    assert_eq!(headers["x-requested-with"], "llama-chat");
    let error = |status, code| (status, Json(json!({"error": code}))).into_response();
    match (body["code"].as_str(), body["name"].as_str()) {
        (Some("right"), Some("my-pc")) => Json(json!({"token": "secret"})).into_response(),
        (Some("right"), _) => error(StatusCode::CONFLICT, "computer-exists"),
        _ => error(StatusCode::NOT_FOUND, "not-found"),
    }
}

async fn connect(
    State(chat): State<Arc<Chat>>,
    Query(query): Query<JsonObject>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    assert_eq!(headers["authorization"], "Bearer secret");
    let refusal = *chat.refusal.lock().unwrap();
    if let Some(status) = refusal {
        return status.into_response();
    }
    let server = query["server"].as_str().unwrap().to_owned();
    let upgrade = upgrade.max_message_size(17 << 20).max_frame_size(17 << 20);
    upgrade.on_upgrade(async move |socket| {
        let client = client(socket).await;
        let _ = chat.connected.send((server, client)).await;
    })
}

async fn client(socket: WebSocket) -> Client {
    let (sink, stream) = socket.split();
    let sink = sink.with(async |message| {
        let text = serde_json::to_string(&message).unwrap();
        Ok::<_, axum::Error>(Message::text(text))
    });
    let stream = stream.filter_map(async |message| match message.ok()? {
        Message::Text(text) => Some(serde_json::from_str(&text).unwrap()),
        _ => None,
    });
    let transport = (Box::pin(sink), Box::pin(stream));
    Client::over(transport, PATIENCE).await.unwrap()
}

impl Setup {
    async fn new() -> Self {
        let (connected, connections) = mpsc::channel(4);
        let chat = Arc::new(Chat {
            connected,
            refusal: Mutex::default(),
        });
        let router = Router::new()
            .route("/api/computers/pair", post(pair))
            .route("/api/computers/connect", get(connect))
            .with_state(Arc::clone(&chat));
        Self {
            chat,
            connections: AsyncMutex::new(connections),
            url: serve(router).await,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_llama-chat-connect"));
        command.arg("--dir").arg(self.dir.path()).args(arguments);
        command.stdin(Stdio::null()).kill_on_drop(true);
        command
    }

    async fn run(&self, arguments: &[&str]) -> Output {
        let output = self.command(arguments).output();
        timeout(PATIENCE, output).await.unwrap().unwrap()
    }

    async fn works(&self, arguments: &[&str]) {
        let output = self.run(arguments).await;
        assert!(output.status.success(), "{arguments:?}: {output:?}");
    }

    /// With this computer paired, and the server `test` that a command starts.
    async fn ready() -> Self {
        let setup = Self::new().await;
        setup
            .works(&["pair", &setup.url, "right", "--name", "My PC"])
            .await;
        let ended = format!("TEST_ENDED={}", setup.ended().display());
        let server = test_server();
        let server = server.to_str().unwrap();
        let variable = "TEST_VARIABLE=b=c";
        setup
            .works(&[
                "add", "test", "--env", variable, "--env", &ended, "--", server, "--port", "1",
            ])
            .await;
        setup
    }

    /// What the server leaves when it has ended by itself.
    fn ended(&self) -> PathBuf {
        self.dir.path().join("ended")
    }

    async fn connection(&self) -> (String, Client) {
        let mut connections = self.connections.lock().await;
        let next = timeout(PATIENCE, connections.recv()).await;
        next.expect("no connection").unwrap()
    }
}

fn test_server() -> PathBuf {
    let program = PathBuf::from(env!("CARGO_BIN_EXE_llama-chat-connect"));
    let name = format!("examples/test_server{}", std::env::consts::EXE_SUFFIX);
    program.with_file_name(name)
}

fn start(setup: &Setup) -> Child {
    setup.command(&["run"]).spawn().unwrap()
}

async fn echo(client: &Client) -> String {
    let arguments = JsonObject::from_iter([("a".to_owned(), json!("čaj"))]);
    let result = client.call("echo", arguments).await.unwrap();
    result.content[0].as_text().unwrap().text.clone()
}

async fn until(what: &str, is_so: impl Fn() -> bool + Send + Sync) {
    let waited = async {
        while !is_so() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(PATIENCE, waited).await.expect(what);
}

#[tokio::test]
async fn offers_a_server_that_it_starts() {
    let setup = Setup::ready().await;
    let _program = start(&setup);
    let (name, client) = setup.connection().await;
    assert_eq!(name, "test");
    let tools = client.tools().await.unwrap();
    assert_eq!(tools.len(), 3);
    assert_eq!(echo(&client).await, r#"{"a":"čaj"} --port 1 b=c"#);

    // One answer that is too large does not end the connection.
    let large = client.call("large", JsonObject::new()).await;
    assert!(large.is_err());
    echo(&client).await;

    assert!(!setup.ended().exists());
    drop(client);
    until("the server goes on", || setup.ended().exists()).await;
    let (_, client) = setup.connection().await;
    echo(&client).await;
}

#[tokio::test]
async fn starts_a_server_again_that_has_ended() {
    let setup = Setup::ready().await;
    let _program = start(&setup);
    let (_, client) = setup.connection().await;
    assert!(client.call("end", JsonObject::new()).await.is_err());
    let (_, client) = setup.connection().await;
    echo(&client).await;
}

#[cfg(unix)]
#[tokio::test]
async fn ends_the_server_with_itself() {
    let setup = Setup::ready().await;
    let mut program = start(&setup);
    let (_, client) = setup.connection().await;
    echo(&client).await;
    let id = program.id().unwrap().to_string();
    Command::new("kill").arg(id).status().await.unwrap();
    let status = timeout(PATIENCE, program.wait()).await.unwrap().unwrap();
    assert!(status.success(), "{status}");
    assert!(setup.ended().exists());
}

#[tokio::test]
async fn offers_a_server_that_runs_already() {
    let service = StreamableHttpService::new(
        || Ok(test_server::TestServer),
        Arc::new(LocalSessionManager::default()),
        rmcp::transport::StreamableHttpServerConfig::default(),
    );
    let server = serve(Router::new().route_service("/mcp", service)).await;
    let setup = Setup::new().await;
    setup
        .works(&["pair", &setup.url, "right", "--name", "my-pc"])
        .await;
    setup
        .works(&["add", "Web", "--url", &format!("{server}/mcp")])
        .await;
    let _program = start(&setup);
    let (name, client) = setup.connection().await;
    assert_eq!(name, "web");
    assert_eq!(client.tools().await.unwrap().len(), 3);
    assert!(echo(&client).await.starts_with(r#"{"a":"čaj"}"#));
}

#[tokio::test]
async fn gives_up_when_the_computer_was_removed() {
    let setup = Setup::ready().await;
    *setup.chat.refusal.lock().unwrap() = Some(StatusCode::UNAUTHORIZED);
    let output = setup.run(&["run"]).await;
    assert!(!output.status.success());
    let said = String::from_utf8(output.stdout).unwrap();
    assert!(said.contains("does not know this computer"), "{said}");
    assert!(!said.contains("secret"));
}

#[tokio::test]
async fn says_why_it_cannot_pair_or_run() {
    let setup = Setup::new().await;
    for (arguments, expected) in [
        (vec!["run"], "not connected yet"),
        (vec!["pair", &setup.url, "wrong"], "code does not work"),
        (vec!["pair", &setup.url, "right", "--name", "x"], "--name"),
        (vec!["pair", "http://example.com", "right"], "https://"),
        (vec!["pair", "http://127.0.0.1:1", "right"], "cannot reach"),
    ] {
        let output = setup.run(&arguments).await;
        assert!(!output.status.success(), "{arguments:?}");
        let said = String::from_utf8(output.stderr).unwrap();
        assert!(said.contains(expected), "{arguments:?}: {said}");
    }
}

#[tokio::test]
async fn a_server_can_be_a_part_of_the_program() {
    let setup = Setup::new().await;
    let login = Login {
        url: setup.url.clone(),
        token: "secret".to_owned(),
        name: "my-pc".to_owned(),
    };
    let relay = Relay::new(login, None);
    let (ended, mut end) = mpsc::channel(1);
    let start: Start = Arc::new(move |connection| {
        let ended = ended.clone();
        tokio::spawn(async move {
            let server = TestServer.serve(connection).await.unwrap();
            let _ = server.waiting().await;
            let _ = ended.send(()).await;
        });
    });
    let servers = [("inside".to_owned(), Source::Inside(start))];
    relay.set(servers.into());
    let connected = async { setup.connections.lock().await.recv().await };
    let (name, client) = timeout(PATIENCE, connected).await.unwrap().unwrap();
    assert_eq!(name, "inside");
    let result = client.call("echo", JsonObject::new()).await.unwrap();
    assert_eq!(result.is_error, Some(false));
    timeout(PATIENCE, relay.stop()).await.unwrap();
    timeout(PATIENCE, end.recv()).await.unwrap().unwrap();
}
