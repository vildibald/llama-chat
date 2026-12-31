#![allow(
    clippy::significant_drop_tightening,
    reason = "connections that live until the end of their test hold up nothing"
)]

use std::time::Instant;

use reqwest::{Client, Method};
use tokio::time::{sleep, timeout};

use super::*;
use crate::{
    config::Computers as Settings,
    testing::{self, McpMock, TestApp},
};

const PATIENCE: Duration = Duration::from_secs(10);
const ALL: &str = "/api/computers";

struct Setup {
    app: TestApp,
    url: String,
    http: Client,
}

impl Setup {
    /// With the users ana and ben, whose names are also their sessions.
    async fn new(edit: impl FnOnce(&mut Config)) -> Self {
        let app = testing::app(|config| {
            config.computers.enabled = true;
            edit(config);
        })
        .await;
        for (id, name) in [(1, "ana"), (2, "ben")] {
            let db = &app.app.db;
            let user = db.ensure_user(id, name).await.unwrap();
            db.add_session(name, user, now_ms() + 60_000).await.unwrap();
        }
        let url = testing::start(&app).await;
        let http = Client::new();
        Self { app, url, http }
    }

    async fn ask(&self, who: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
        let request = self.http.request(method, format!("{}{path}", self.url));
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat")
            .json(&body);
        let response = request.send().await.unwrap();
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or_default())
    }

    async fn get(&self, who: &str, path: &str) -> Value {
        let (status, body) = self.ask(who, Method::GET, path, Value::Null).await;
        assert_eq!(status, 200, "{body}");
        body
    }

    async fn code(&self, who: &str) -> String {
        let path = "/api/computers/codes";
        let (status, body) = self.ask(who, Method::POST, path, Value::Null).await;
        assert_eq!(status, 201);
        body["code"].as_str().unwrap().to_owned()
    }

    /// Without a session, like the program.
    async fn pair(&self, code: &str, name: &str) -> (u16, Value) {
        let body = json!({"code": code, "name": name});
        self.ask("", Method::POST, "/api/computers/pair", body)
            .await
    }

    /// The token of a new computer.
    async fn computer(&self, who: &str, name: &str) -> String {
        let (status, body) = self.pair(&self.code(who).await, name).await;
        assert_eq!(status, 200, "{body}");
        body["token"].as_str().unwrap().to_owned()
    }

    async fn id(&self, who: &str) -> i64 {
        self.get(who, ALL).await["computers"][0]["id"]
            .as_i64()
            .unwrap()
    }

    /// The names of the tools that a user has from computers.
    fn tools(&self, user: i64) -> Vec<String> {
        let servers = self.app.app.computers.servers(user).into_iter();
        let tools = servers.flat_map(|server| server.tools);
        tools.map(|tool| tool.name).collect()
    }

    async fn until(&self, user: i64, tools: &[&str]) {
        let begin = Instant::now();
        while self.tools(user) != tools {
            assert!(begin.elapsed() < PATIENCE, "{:?}", self.tools(user));
            sleep(Duration::from_millis(5)).await;
        }
    }
}

#[tokio::test]
async fn a_code_works_once_and_not_for_long() {
    let setup = Setup::new(|_| {}).await;
    let (old, code) = (setup.code("ana").await, setup.code("ana").await);
    let wrong = (404, json!({"error": "not-found"}));
    assert_eq!(setup.pair(&old, "pc").await, wrong, "replaced");
    assert_eq!(setup.pair("", "pc").await, wrong);
    let (status, _) = setup.pair(&code, "PC!").await;
    assert_eq!(status, 403, "a wrong name does not use it up");
    let (status, body) = setup.pair(&code, "pc").await;
    assert_eq!(status, 200);
    assert_eq!(body["token"].as_str().unwrap().len(), 43);
    assert_eq!(setup.pair(&code, "other").await, wrong);

    let db = &setup.app.app.db;
    let expired = db.add_pairing_code(1, now_ms()).await.unwrap();
    assert_eq!(setup.pair(&expired, "other").await, wrong);
}

#[tokio::test]
async fn names_are_unique_and_there_are_not_many() {
    let setup = Setup::new(|_| {}).await;
    setup.computer("ana", "pc-0").await;
    let code = setup.code("ana").await;
    let taken = (409, json!({"error": "computer-exists"}));
    assert_eq!(setup.pair(&code, "pc-0").await, taken);
    assert_eq!(setup.pair(&code, "pc-1").await.0, 200, "still valid");
    for name in ["pc-2", "pc-3", "pc-4"] {
        setup.computer("ana", name).await;
    }
    let full = (400, json!({"error": "too-many-computers"}));
    assert_eq!(setup.pair(&setup.code("ana").await, "pc-5").await, full);
    setup.computer("ben", "pc-0").await;
}

#[tokio::test]
async fn only_the_owner_has_the_tools() {
    let setup = Setup::new(|_| {}).await;
    let mock = McpMock::start(&["draw"]).await;
    let token = setup.computer("ana", "pc").await;
    let _open = mock.connect(&setup.url, &token, "blender").await.unwrap();
    setup.until(1, &["pc-blender__draw"]).await;

    let computers = &setup.app.app.computers;
    assert_eq!(computers.servers(2), []);
    assert!(computers.find(2, "pc-blender__draw").is_none());
    let tool = computers.find(1, "pc-blender__draw").unwrap();
    assert_eq!(tool.shown(), json!({"computer": "pc", "tool": "draw"}));
    assert_eq!(tool.call(Map::new()).await.text, "draw ran");

    let has = |servers: &Value| {
        let mut servers = servers["servers"].as_array().unwrap().iter();
        servers.any(|server| server["name"] == "pc-blender")
    };
    assert!(has(&setup.get("ana", "/api/tools").await));
    assert!(!has(&setup.get("ben", "/api/tools").await));

    let list = setup.get("ana", ALL).await;
    let expected = json!([{"name": "pc-blender", "online": true}]);
    assert_eq!(list["computers"][0]["servers"], expected);
    assert_eq!(list["yolo"], false);
    assert_eq!(setup.get("ben", ALL).await["computers"], json!([]));
    let id = setup.id("ana").await;
    for path in [format!("{ALL}/{id}"), format!("{ALL}/{id}/allowed")] {
        setup.ask("ben", Method::DELETE, &path, Value::Null).await;
    }
    assert_eq!(setup.tools(1), ["pc-blender__draw"]);
}

#[tokio::test]
async fn removing_a_computer_ends_its_connections() {
    let setup = Setup::new(|_| {}).await;
    let mock = McpMock::start(&["draw"]).await;
    let token = setup.computer("ana", "pc").await;
    let open = mock.connect(&setup.url, &token, "blender").await.unwrap();
    setup.until(1, &["pc-blender__draw"]).await;
    let path = format!("{ALL}/{}", setup.id("ana").await);
    let removed = setup.ask("ana", Method::DELETE, &path, Value::Null).await;
    assert_eq!(removed.0, 204);
    timeout(PATIENCE, open).await.unwrap().unwrap();
    setup.until(1, &[]).await;
    let again = mock.connect(&setup.url, &token, "blender").await;
    assert_eq!(again.unwrap_err(), 401);
    let (status, _) = setup.ask("ana", Method::DELETE, &path, Value::Null).await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn follows_the_tools_and_the_connection() {
    let setup = Setup::new(|_| {}).await;
    let mock = McpMock::start(&["draw"]).await;
    let token = setup.computer("ana", "pc").await;
    let first = mock.connect(&setup.url, &token, "b").await.unwrap();
    setup.until(1, &["pc-b__draw"]).await;
    mock.lock().tools.push("save");
    setup.until(1, &["pc-b__draw", "pc-b__save"]).await;

    // The end of the old one was not noticed.
    let second = mock.connect(&setup.url, &token, "b").await.unwrap();
    timeout(PATIENCE, first).await.unwrap().unwrap();
    setup.until(1, &["pc-b__draw", "pc-b__save"]).await;
    // Also longer than a silence may be.
    sleep(Duration::from_millis(1200)).await;
    assert!(!second.is_finished());

    second.abort();
    setup.until(1, &[]).await;
}

#[tokio::test]
async fn refuses_wrong_names_tokens_and_too_many() {
    let docs = McpMock::start(&["create"]).await;
    let setup = Setup::new(|config| {
        config
            .mcp_servers
            .insert("pc-docs".into(), docs.config.clone());
    })
    .await;
    let mock = McpMock::start(&["draw"]).await;
    let token = setup.computer("ana", "pc").await;
    let connect = async |token: &str, name: &str| {
        let connected = mock.connect(&setup.url, token, name).await;
        connected.map(drop).err()
    };
    assert_eq!(connect("wrong", "a").await, Some(401));
    for name in ["docs", "", "A", "a_b", "a-name-that-is-too-long"] {
        assert_eq!(connect(&token, name).await, Some(403), "{name}");
    }
    // The same name from another computer.
    let other = setup.computer("ana", "pc-a").await;
    assert_eq!(connect(&token, "a-b").await, None);
    assert_eq!(connect(&other, "b").await, Some(403));
    for i in 1..10 {
        assert_eq!(connect(&token, &format!("s{i}")).await, None);
    }
    assert_eq!(connect(&token, "s10").await, Some(400));
    assert_eq!(connect(&other, "s10").await, None);
}

#[tokio::test]
async fn does_not_exist_unless_the_operator_wants_it() {
    let setup = Setup::new(|config| config.computers = Settings::default()).await;
    assert_eq!(setup.get("ana", ALL).await, json!({"enabled": false}));
    for (method, path) in [
        (Method::POST, "/api/computers/codes"),
        (Method::PUT, "/api/computers/yolo"),
        (Method::DELETE, "/api/computers/1"),
    ] {
        let (status, _) = setup.ask("ana", method, path, Value::Null).await;
        assert_eq!(status, 404, "{path}");
    }
    let code = setup.app.app.db.add_pairing_code(1, now_ms() + 60_000);
    assert_eq!(setup.pair(&code.await.unwrap(), "pc").await.0, 404);
    let mock = McpMock::start(&[]).await;
    let refused = mock.connect(&setup.url, "x", "a").await;
    assert_eq!(refused.unwrap_err(), 404);
}

#[tokio::test]
async fn needs_a_session() {
    let setup = Setup::new(|_| {}).await;
    for (method, path) in [
        (Method::GET, ALL),
        (Method::POST, "/api/computers/codes"),
        (Method::PUT, "/api/computers/yolo"),
        (Method::DELETE, "/api/computers/1"),
        (Method::DELETE, "/api/computers/1/allowed"),
        (Method::POST, "/api/conversations/x/approvals/x"),
    ] {
        let (status, _) = setup.ask("", method, path, Value::Null).await;
        assert_eq!(status, 401, "{path}");
    }
}
