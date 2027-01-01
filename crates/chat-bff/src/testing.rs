//! A server for tests, with stand-ins for llama-lb and the single sign-on provider.

mod llama_lb;
mod mcp;
mod provider;

use std::{collections::BTreeMap, net::SocketAddr, sync::Arc};

use axum::Router;
use tempfile::TempDir;
use tokio::net::TcpListener;

pub use llama_lb::{KEY, LlamaLbMock, Made, Reply, TOKEN, Then};
pub use mcp::McpMock;
pub use provider::ProviderMock;

use crate::{
    config::{
        Computers, Config, Database, Limits, LlamaLb, Memory, Secret, Security, Server, Skills, Web,
    },
    db::Db,
    server,
    state::App,
};

pub struct TestApp {
    pub app: Arc<App>,
    _dir: TempDir,
}

/// 32 bytes.
pub fn secret(byte: u8) -> Secret {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    Secret::new(STANDARD.encode([byte; 32]))
}

pub async fn app(edit: impl FnOnce(&mut Config)) -> TestApp {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(&dir.path().join("test.sqlite")).await.unwrap();
    TestApp {
        app: app_with(db, edit),
        _dir: dir,
    }
}

/// With the database of another one.
pub fn app_with(db: Db, edit: impl FnOnce(&mut Config)) -> Arc<App> {
    let mut config = Config {
        server: Server::default(),
        database: Database::default(),
        security: Security {
            secret: secret(1),
            session_hours: 12,
        },
        llama_lb: LlamaLb {
            url: "http://127.0.0.1:1".into(),
        },
        oidc: None,
        mcp_servers: BTreeMap::new(),
        computers: Computers::default(),
        skills: Skills::default(),
        memory: Memory::default(),
        web: Web::default(),
        limits: Limits::default(),
    };
    edit(&mut config);
    assert_eq!(config.problems(), Vec::<String>::new());
    Arc::new(App::new(&config, db).unwrap())
}

/// Runs a server until the test ends, and returns its address.
pub async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = app.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async { axum::serve(listener, app).await });
    url
}

pub async fn start(app: &TestApp) -> String {
    spawn(server::app(Arc::clone(&app.app))).await
}
