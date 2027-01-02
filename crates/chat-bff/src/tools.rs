//! What the model can call, and `GET /api/tools`. The tools come from [`crate::mcp`], those of one user
//! from [`crate::computers`], and those for pictures and videos from [`crate::media`]. Those of [`crate::skills`] decide which of them the model
//! gets.

use std::{pin::Pin, sync::Arc};

use axum::{Extension, Json, Router, extract::State, middleware, routing::get};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::{
    auth::{self, Session},
    db::User,
    documents, keys, media, memory,
    state::App,
    web_search,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tool {
    /// For the model. Begins with the name of the server.
    pub name: String,
    /// For the user.
    pub title: String,
    pub description: String,
    /// The JSON schema of the arguments.
    #[serde(skip)]
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Server {
    pub name: String,
    /// Without a connection, there are no tools.
    pub online: bool,
    pub tools: Vec<Tool>,
}

/// Something else than text that a tool returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub mime: String,
    pub content: Vec<u8>,
}

/// A web page that a tool has used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Source {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Output {
    /// What the model gets to read.
    pub text: String,
    /// Only for the user.
    pub files: Vec<File>,
    /// The ids of videos that are being made.
    pub videos: Vec<String>,
    /// The model that made them, for the user.
    pub model: Option<String>,
    /// For the user, and what makes the addresses in the text known.
    pub sources: Vec<Source>,
    /// The model gets to see the pictures in the files, which are of its own actions.
    pub is_seen: bool,
    pub is_error: bool,
}

impl Output {
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
            ..Self::default()
        }
    }
}

pub type Call<'a> = Pin<Box<dyn Future<Output = Output> + Send + 'a>>;

pub trait Tools: Send + Sync {
    fn servers(&self) -> Vec<Server>;

    /// Whether a tool can be called now, also one that is not in the list.
    fn has(&self, name: &str) -> bool {
        let servers = self.servers();
        servers
            .iter()
            .any(|server| server.tools.iter().any(|tool| tool.name == name))
    }

    /// Runs one of the listed tools. Dropping the future cancels it.
    fn call<'a>(&'a self, name: &'a str, arguments: Map<String, Value>) -> Call<'a>;
}

/// The tools without those that are off, by their own name or that of their server.
pub fn switched_on(servers: Vec<Server>, off: &[String]) -> Vec<Tool> {
    let servers = servers
        .into_iter()
        .filter(|server| !off.contains(&server.name));
    let tools = servers.flat_map(|server| server.tools);
    tools.filter(|tool| !off.contains(&tool.name)).collect()
}

/// A number in the arguments of a call. Small models also write numbers as text.
pub fn number(arguments: &Map<String, Value>, field: &str) -> Option<usize> {
    let value = arguments.get(field)?;
    let text = value.as_str().and_then(|text| text.trim().parse().ok());
    text.or_else(|| value.as_u64())
        .and_then(|number| usize::try_from(number).ok())
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/tools", get(list))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Json<Value> {
    let mut servers = servers(&app, &user).await;
    let on = switched_on(servers.clone(), &[]);
    servers.extend(app.skills.server(&on));
    Json(json!({"servers": servers}))
}

/// All servers for a user, but not the skills, which depend on the others.
pub async fn servers(app: &App, user: &User) -> Vec<Server> {
    let mut servers = app.tools.servers();
    servers.extend(app.computers.servers(user.id));
    // Without llama-lb, the list of the models already fails with a reason.
    if let Some(key) = keys::of(app, user)
        && let Ok(models) = app.llama_lb.models(&key).await
    {
        servers.extend(media::tools::server(
            &models,
            media::tools::Choices::default(),
        ));
    }
    servers.push(documents::server());
    if memory::is_on(app, user) {
        servers.push(memory::server());
    }
    if app.web.is_some() {
        servers.push(web_search::server());
    }
    servers
}
