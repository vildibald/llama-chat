//! `/api/computers`: the MCP servers on the computers of users, see docs/computers.md. Only their
//! owner gets them, and they ask before they run.

mod approvals;
mod connection;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::{delete, get, post, put},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::time::timeout;

use self::{approvals::Waiting, connection::Connection};
use crate::{
    auth::{self, Failure, Session},
    config::{self, Config},
    db::{Db, NotPaired, now_ms},
    mcp::{Found, Online},
    state::App,
    tools::{Output, Server, Tool},
};

pub use approvals::Decision;

/// How long a code for a new computer works.
const CODE_MS: i64 = 10 * 60 * 1000;
const GOODBYE: Duration = Duration::from_secs(2);

type Body<T> = Result<Json<T>, JsonRejection>;

pub struct Computers {
    is_enabled: bool,
    timeout: Duration,
    /// The servers of the operator, whose names nobody else can use.
    operators: Vec<String>,
    connections: Mutex<Vec<Arc<Connection>>>,
    /// The questions to users, by their id.
    waiting: Mutex<HashMap<String, Waiting>>,
}

/// A tool of a user, as it is at the moment.
#[derive(Clone)]
pub struct Offered {
    connection: Arc<Connection>,
    online: Online,
    found: Found,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Computers {
    pub fn new(config: &Config) -> Self {
        Self {
            is_enabled: config.computers.enabled,
            timeout: Duration::from_secs(config.computers.timeout_secs.into()),
            operators: config.mcp_servers.keys().cloned().collect(),
            connections: Mutex::default(),
            waiting: Mutex::default(),
        }
    }

    /// Those of a user that are connected.
    fn of(&self, user: i64) -> Vec<Arc<Connection>> {
        let connections = lock(&self.connections);
        let own = connections.iter().filter(|one| one.user == user);
        let mut own: Vec<_> = own.cloned().collect();
        drop(connections);
        own.sort_by(|a, b| a.name.cmp(&b.name));
        own
    }

    pub fn servers(&self, user: i64) -> Vec<Server> {
        let servers = self.of(user).into_iter().map(|connection| {
            let online = connection.online();
            Server {
                name: connection.name.clone(),
                online: online.is_some(),
                tools: online
                    .into_iter()
                    .flat_map(|online| online.tools.into_iter().map(|found| found.tool))
                    .collect(),
            }
        });
        servers.collect()
    }

    /// The tool of a user with this name. That of another user does not exist.
    pub fn find(&self, user: i64, tool: &str) -> Option<Offered> {
        self.of(user).into_iter().find_map(|connection| {
            let online = connection.online()?;
            let found = online.find(tool)?.clone();
            Some(Offered {
                connection,
                online,
                found,
            })
        })
    }

    /// The names of the servers of a user that control a desktop.
    pub fn desktops(&self, user: i64) -> Vec<String> {
        let desktops = self.of(user).into_iter().filter(|one| one.is_desktop());
        desktops.map(|one| one.name.clone()).collect()
    }

    fn disconnect(&self, computer: i64) {
        let connections = lock(&self.connections);
        for connection in connections.iter().filter(|one| one.computer == computer) {
            connection.end.cancel();
        }
    }
}

impl Offered {
    /// What the user has to know to decide.
    pub fn shown(&self) -> Value {
        let mut shown =
            json!({"computer": self.connection.computer_name, "tool": self.found.tool.title});
        if self.is_desktop() {
            shown["whole_answer"] = true.into();
        }
        shown
    }

    /// Whether it controls the desktop. Then, the user allows it for a whole answer, because nobody
    /// wants to allow each click.
    pub const fn is_desktop(&self) -> bool {
        self.online.is_desktop
    }

    /// Whether it is the same tool of the same computer.
    pub fn is_same(&self, other: &Self) -> bool {
        self.connection.computer == other.connection.computer
            && self.definition() == other.definition()
    }

    /// Tells a desktop that the answer which has used it is over.
    pub async fn end_answer(&self) {
        let ended = timeout(GOODBYE, self.online.end_answer()).await;
        if !matches!(ended, Ok(Ok(()))) {
            // It also ends when it hears nothing more.
            tracing::debug!("{} did not hear the end", self.connection.name);
        }
    }

    /// Of all that tells the user and the model what the tool does.
    fn definition(&self) -> Vec<u8> {
        let Tool {
            name,
            title,
            description,
            parameters,
        } = &self.found.tool;
        let definition = json!([name, title, description, parameters]);
        Sha256::digest(definition.to_string()).to_vec()
    }

    /// Whether it can run without asking.
    pub async fn is_allowed(&self, db: &Db) -> anyhow::Result<bool> {
        let Connection { user, computer, .. } = *self.connection;
        if db.runs_without_asking(user).await? {
            return Ok(true);
        }
        let tool = &self.found.tool.name;
        db.is_tool_allowed(computer, tool, &self.definition()).await
    }

    /// Lets it run without asking from now on.
    pub async fn allow(&self, db: &Db) -> anyhow::Result<()> {
        let tool = &self.found.tool.name;
        db.allow_tool(self.connection.computer, tool, &self.definition())
            .await
    }

    pub async fn call(&self, arguments: Map<String, Value>) -> Output {
        let doubt = &self.connection.doubt;
        self.online.call(&self.found, arguments, doubt).await
    }
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    let for_page = Router::new()
        .route("/api/computers/codes", post(add_code))
        .route("/api/computers/yolo", put(yolo))
        .route("/api/computers/{id}", delete(remove))
        .route("/api/computers/{id}/allowed", delete(forget))
        .route(
            "/api/conversations/{id}/approvals/{question}",
            post(approvals::answer),
        )
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ));
    // The program on the computer has no session.
    let for_program = Router::new()
        .route("/api/computers/pair", post(pair))
        .route("/api/computers/connect", get(connection::connect));
    let list = Router::new()
        .route("/api/computers", get(list))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ));
    for_page
        .merge(for_program)
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            require_enabled,
        ))
        // The page learns from it whether there is all this.
        .merge(list)
        .layer(middleware::from_fn(auth::guard))
}

async fn require_enabled(
    State(app): State<Arc<App>>,
    request: axum::extract::Request,
    next: Next,
) -> Result<Response, Failure> {
    if !app.computers.is_enabled {
        return Err(Failure::NotFound);
    }
    Ok(next.run(request).await)
}

async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Result<Json<Value>, Failure> {
    if !app.computers.is_enabled {
        return Ok(Json(json!({"enabled": false})));
    }
    let connections = app.computers.of(user.id);
    let mut computers = Vec::new();
    for computer in app.db.computers(user.id).await? {
        let own = connections.iter().filter(|one| one.computer == computer.id);
        let servers = own.map(|one| json!({"name": one.name, "online": one.online().is_some()}));
        let servers: Vec<_> = servers.collect();
        let mut shown = json!(computer);
        shown["servers"] = servers.into();
        shown["allowed"] = json!(app.db.allowed_tools(computer.id).await?);
        computers.push(shown);
    }
    let yolo = app.db.runs_without_asking(user.id).await?;
    Ok(Json(
        json!({"enabled": true, "yolo": yolo, "computers": computers}),
    ))
}

async fn add_code(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Result<(StatusCode, Json<Value>), Failure> {
    let expires_at = now_ms() + CODE_MS;
    let code = app.db.add_pairing_code(user.id, expires_at).await?;
    let code = json!({"code": code, "expires_at": expires_at});
    Ok((StatusCode::CREATED, Json(code)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    code: String,
    name: String,
}

/// Gives the program on a computer its token. The code says for which user.
async fn pair(State(app): State<Arc<App>>, body: Body<Pair>) -> Result<Json<Value>, Failure> {
    let Json(Pair { code, name }) = body.map_err(|_| Failure::BadRequest)?;
    if !config::is_mcp_name(&name) {
        return Err(Failure::BadName);
    }
    let token = app.db.pair(&code, &name).await?;
    let token = token.map_err(|reason| match reason {
        NotPaired::WrongCode => Failure::NotFound,
        NotPaired::NameTaken => Failure::ComputerExists,
        NotPaired::TooMany => Failure::TooManyComputers,
    })?;
    tracing::info!(name, "new computer of a user");
    Ok(Json(json!({"token": token})))
}

async fn remove(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Failure> {
    if !app.db.delete_computer(user.id, id).await? {
        return Err(Failure::NotFound);
    }
    // After that, no new connection can begin.
    app.computers.disconnect(id);
    Ok(StatusCode::NO_CONTENT)
}

async fn forget(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Failure> {
    app.db.forget_allowed_tools(user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Yolo {
    on: bool,
}

async fn yolo(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    body: Body<Yolo>,
) -> Result<StatusCode, Failure> {
    let Json(Yolo { on }) = body.map_err(|_| Failure::BadRequest)?;
    app.db.run_without_asking(user.id, on).await?;
    tracing::info!(username = user.username, on, "YOLO mode");
    if on {
        app.computers.allow_waiting(user.id);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
