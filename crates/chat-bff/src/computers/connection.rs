//! The WebSocket to one MCP server on the computer of a user. It has the messages of MCP as text, and
//! the program on the computer passes them on.

use std::{
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, Instant},
};

use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, header},
    response::Response,
};
use mcp_client::{
    Client, Error,
    model::{ClientJsonRpcMessage, ServerJsonRpcMessage},
};
use serde::Deserialize;
use tokio::{
    sync::{Notify, mpsc},
    time::{interval, sleep},
};
use tokio_stream::wrappers::ReceiverStream;
use tokio_util::sync::{CancellationToken, PollSender};

use super::{Computers, lock};
use crate::{
    auth::Failure,
    config,
    db::Computer,
    mcp::{Online, REFRESH},
    state::App,
};

const MAX_SERVERS: usize = 10;
/// A little more than the 16 MiB that the program passes on.
const MAX_MESSAGE: usize = 17 << 20;
/// Proxies often close a connection after a minute without data.
const PING: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 30_000 });
/// A computer that sleeps does not say goodbye.
const SILENCE: Duration = Duration::from_millis(if cfg!(test) { 1000 } else { 90_000 });

pub struct Connection {
    pub user: i64,
    /// Its id.
    pub computer: i64,
    pub computer_name: String,
    /// Of the computer and the server. The names of the tools begin with it.
    pub name: String,
    /// None until the server has listed its tools.
    online: RwLock<Option<Online>>,
    /// A call has failed in a way that makes a new look necessary.
    pub doubt: Notify,
    pub end: CancellationToken,
}

impl Connection {
    pub fn online(&self) -> Option<Online> {
        let online = self.online.read().unwrap_or_else(PoisonError::into_inner);
        online.clone()
    }

    pub fn is_desktop(&self) -> bool {
        self.online().is_some_and(|online| online.is_desktop)
    }

    fn set(&self, online: Online) {
        *self.online.write().unwrap_or_else(PoisonError::into_inner) = Some(online);
    }

    /// Asks for the tools now and then. Returns when the server is gone.
    async fn watch(&self, client: Client) -> Error {
        let client = Arc::new(client);
        loop {
            match Online::look(&self.name, &client).await {
                Ok(online) => self.set(online),
                Err(error) => return error,
            }
            tokio::select! {
                () = sleep(REFRESH) => {}
                () = self.doubt.notified() => {}
            }
        }
    }
}

impl Computers {
    /// A new connection of a server takes the place of the old one, whose end nobody may have noticed.
    fn add(&self, new: Arc<Connection>) -> Result<(), Failure> {
        let mut all = lock(&self.connections);
        let same = |one: &Arc<Connection>| one.user == new.user && one.name == new.name;
        if let Some(at) = all.iter().position(same) {
            // `a-b` and `c` make the same name as `a` and `b-c`.
            if all[at].computer != new.computer {
                return Err(Failure::BadName);
            }
            all[at].end.cancel();
            all[at] = new;
        } else {
            let own = all.iter().filter(|one| one.computer == new.computer);
            if own.count() >= MAX_SERVERS {
                return Err(Failure::TooManyComputers);
            }
            all.push(new);
        }
        drop(all);
        Ok(())
    }

    fn remove(&self, old: &Arc<Connection>) {
        lock(&self.connections).retain(|one| !Arc::ptr_eq(one, old));
    }
}

#[derive(Deserialize)]
pub struct Wanted {
    /// Its name on the computer.
    server: String,
}

pub async fn connect(
    State(app): State<Arc<App>>,
    Query(Wanted { server }): Query<Wanted>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Failure> {
    let token = headers.get(header::AUTHORIZATION);
    let token = token.and_then(|value| value.to_str().ok()?.strip_prefix("Bearer "));
    let token = token.ok_or(Failure::NotLoggedIn)?.to_owned();
    let computer = app.db.computer_of(&token).await?;
    let computer = computer.ok_or(Failure::NotLoggedIn)?;
    let name = format!("{}-{server}", computer.name);
    if !config::is_mcp_name(&server) || app.computers.operators.contains(&name) {
        return Err(Failure::BadName);
    }
    let Computer { id, user_id, .. } = computer;
    let connection = Arc::new(Connection {
        user: user_id,
        computer: id,
        computer_name: computer.name,
        name,
        online: RwLock::default(),
        doubt: Notify::new(),
        end: app.stop.child_token(),
    });
    app.computers.add(Arc::clone(&connection))?;
    let guard = Registered {
        app: Arc::clone(&app),
        connection,
    };
    // The user can have removed the computer since the first look.
    if app.db.computer_of(&token).await?.is_none() {
        return Err(Failure::NotLoggedIn);
    }
    Ok(upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(async move |socket| {
            guard.serve(socket).await;
            if let Err(error) = app.db.computer_of(&token).await {
                tracing::warn!("{error:#}");
            }
        }))
}

/// Is in the list as long as it lives.
struct Registered {
    app: Arc<App>,
    connection: Arc<Connection>,
}

impl Drop for Registered {
    fn drop(&mut self) {
        self.app.computers.remove(&self.connection);
    }
}

impl Registered {
    async fn serve(&self, socket: WebSocket) {
        let (outgoing, to_send) = mpsc::channel(16);
        let (received, incoming) = mpsc::channel(16);
        let transport = (PollSender::new(outgoing), ReceiverStream::new(incoming));
        let work = async {
            match Client::over(transport, self.app.computers.timeout).await {
                Ok(client) => self.connection.watch(client).await,
                Err(error) => error,
            }
        };
        let name = &self.connection.name;
        tokio::select! {
            () = self.connection.end.cancelled() => {}
            () = pass_on(socket, to_send, received) => {}
            error = work => tracing::debug!("the server {name} of a user is gone: {error}"),
        }
    }
}

/// Moves messages between the socket and the client. Returns when one of them is gone.
async fn pass_on(
    mut socket: WebSocket,
    mut to_send: mpsc::Receiver<ClientJsonRpcMessage>,
    received: mpsc::Sender<ServerJsonRpcMessage>,
) {
    let mut ping = interval(PING);
    let mut heard = Instant::now();
    loop {
        let message = tokio::select! {
            message = to_send.recv() => {
                let Some(Ok(text)) = message.map(|message| serde_json::to_string(&message)) else {
                    return;
                };
                Message::text(text)
            }
            _ = ping.tick() => {
                if heard.elapsed() > SILENCE {
                    return;
                }
                Message::Ping(Vec::new().into())
            }
            message = socket.recv() => {
                heard = Instant::now();
                match message {
                    Some(Ok(Message::Text(text))) => match serde_json::from_str(&text) {
                        Ok(message) => {
                            if received.send(message).await.is_err() {
                                return;
                            }
                        }
                        Err(error) => tracing::debug!("not a message of MCP: {error}"),
                    },
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                    _ => return,
                }
                continue;
            }
        };
        // A computer that takes nothing any more must not hold this up.
        let sent = tokio::time::timeout(SILENCE, socket.send(message)).await;
        if !matches!(sent, Ok(Ok(()))) {
            return;
        }
    }
}
