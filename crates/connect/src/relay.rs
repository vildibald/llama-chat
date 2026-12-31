//! Keeps a connection to llama-chat for each server, and passes the messages of MCP on. The server
//! runs as long as its connection.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Display,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use http::{HeaderName, HeaderValue, StatusCode, header::AUTHORIZATION};
use rmcp::{
    RoleClient,
    model::ClientJsonRpcMessage,
    transport::{
        StreamableHttpClientTransport, TokioChildProcess, Transport,
        streamable_http_client::StreamableHttpClientTransportConfig, which_command,
    },
};
use tokio::{
    net::TcpStream,
    signal,
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{self, Message, client::IntoClientRequest as _, protocol::WebSocketConfig},
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use url::Url;

use crate::files::{How, Login};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Of a message of a server. llama-chat takes a little more.
const MAX_MESSAGE: usize = 16 << 20;
const CONNECT: Duration = Duration::from_secs(30);
/// llama-chat sends something every 30 seconds.
const SILENCE: Duration = Duration::from_secs(90);
/// Between attempts. Doubles until the longest.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// Why there is no connection.
enum Refused {
    /// Trying again has no use.
    ForGood(&'static str),
    Now(anyhow::Error),
}

/// Runs until the user ends it, or no server can be connected any more.
pub async fn run(login: Login, servers: BTreeMap<String, How>) -> Result<()> {
    println!("Connecting {:?} to {}", login.name, login.url);
    let stop = CancellationToken::new();
    let tasks = TaskTracker::new();
    for (name, how) in servers {
        tasks.spawn(keep(login.clone(), name, how, stop.clone()));
    }
    tasks.close();
    tokio::select! {
        () = tasks.wait() => bail!("nothing is connected any more"),
        () = asked_to_stop() => {}
    }
    println!("Stopping");
    stop.cancel();
    // The servers end properly.
    tasks.wait().await;
    Ok(())
}

async fn asked_to_stop() {
    #[cfg(unix)]
    if let Ok(mut terminate) = signal::unix::signal(signal::unix::SignalKind::terminate()) {
        tokio::select! {
            _ = signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
        return;
    }
    let _ = signal::ctrl_c().await;
}

fn say(name: &str, what: impl Display) {
    println!("{name}: {what}");
}

/// Connects a server again and again.
async fn keep(login: Login, name: String, how: How, stop: CancellationToken) {
    let mut wait = FIRST_WAIT;
    while !stop.is_cancelled() {
        let begin = Instant::now();
        let connected = tokio::select! {
            connected = connect(&login, &name) => connected,
            () = stop.cancelled() => return,
        };
        let error = match connected {
            Ok(socket) => serve(&name, &how, socket, &stop).await,
            Err(Refused::ForGood(reason)) => {
                say(&name, reason);
                return;
            }
            Err(Refused::Now(error)) => Err(error),
        };
        if stop.is_cancelled() {
            return;
        }
        if begin.elapsed() > LONGEST_WAIT {
            wait = FIRST_WAIT;
        }
        let reason = error.map_or_else(|error| format!("{error:#}"), |()| "disconnected".into());
        say(
            &name,
            format!("{reason}. Trying again in {} s", wait.as_secs()),
        );
        tokio::select! {
            () = sleep(wait) => {}
            () = stop.cancelled() => return,
        }
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

async fn connect(login: &Login, server: &str) -> Result<Socket, Refused> {
    let now = |error: anyhow::Error| Refused::Now(error);
    let request = || {
        let mut url = Url::parse(&login.url)?.join("api/computers/connect")?;
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|()| anyhow!("{url} is not an address"))?;
        url.query_pairs_mut().append_pair("server", server);
        let mut request = url.as_str().into_client_request()?;
        let mut token = HeaderValue::from_str(&format!("Bearer {}", login.token))?;
        token.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, token);
        anyhow::Ok(request)
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_MESSAGE));
    // Small messages must not wait for each other.
    let connecting = connect_async_with_config(request().map_err(now)?, Some(config), true);
    let connected = timeout(CONNECT, connecting).await;
    let connected = connected.map_err(|_| now(anyhow!("llama-chat does not answer")))?;
    match connected {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::Error::Http(response)) => Err(match response.status() {
            StatusCode::UNAUTHORIZED => Refused::ForGood(
                "llama-chat does not know this computer any more. Use `pair` with a new code.",
            ),
            StatusCode::FORBIDDEN => Refused::ForGood(
                "llama-chat does not accept this name, because another server has it. Choose \
                 another one.",
            ),
            StatusCode::NOT_FOUND => {
                Refused::ForGood("This llama-chat does not let computers connect.")
            }
            StatusCode::BAD_REQUEST | StatusCode::UPGRADE_REQUIRED => Refused::ForGood(
                "llama-chat refuses the connection. There can be 10 servers at once. If there are \
                 fewer, its reverse proxy may not let WebSockets through.",
            ),
            status => now(anyhow!("llama-chat answered {status}")),
        }),
        Err(error) => Err(now(anyhow!(error).context("cannot reach llama-chat"))),
    }
}

async fn serve(name: &str, how: &How, socket: Socket, stop: &CancellationToken) -> Result<()> {
    match how {
        How::Command { command, args, env } => {
            let found = which_command(command)
                .with_context(|| format!("the program {command:?} was not found"))?;
            let mut program = found;
            program.args(args).envs(env);
            // What it says about itself goes to the terminal.
            let (mut server, _) = TokioChildProcess::builder(program)
                .max_line_length(MAX_MESSAGE)
                .spawn()
                .with_context(|| format!("cannot start {command:?}"))?;
            say(name, "connected");
            let end = pass_on(&mut server, socket, stop).await;
            server.graceful_shutdown().await.context("stopping it")?;
            end
        }
        How::Address { url, headers } => {
            let mut custom = HashMap::new();
            for (header, value) in headers {
                let wrong = || format!("the header {header:?} is not valid");
                let header = HeaderName::from_bytes(header.as_bytes()).with_context(wrong)?;
                custom.insert(header, HeaderValue::from_str(value).with_context(wrong)?);
            }
            let config =
                StreamableHttpClientTransportConfig::with_uri(url.as_str()).custom_headers(custom);
            let mut server = StreamableHttpClientTransport::from_config(config);
            say(name, "connected");
            let end = pass_on(&mut server, socket, stop).await;
            let _ = server.close().await;
            end
        }
    }
}

/// Passes messages on in both directions, until one side ends.
async fn pass_on<T>(server: &mut T, socket: Socket, stop: &CancellationToken) -> Result<()>
where
    T: Transport<RoleClient>,
{
    let (mut to_chat, mut from_chat) = socket.split();
    // At most one at a time, which keeps the order. Meanwhile, what the server says goes on.
    let mut sending = None;
    let end = loop {
        tokio::select! {
            () = stop.cancelled() => break Ok(()),
            sent = async { sending.as_mut().expect("checked").await }, if sending.is_some() => {
                sending = None;
                if let Err(error) = sent {
                    break Err(anyhow::Error::from(error).context("the server does not work"));
                }
            }
            message = timeout(SILENCE, from_chat.next()), if sending.is_none() => {
                let message = match message {
                    Err(_) => break Err(anyhow!("llama-chat is silent")),
                    Ok(None | Some(Ok(Message::Close(_)))) => break Ok(()),
                    Ok(Some(Err(_))) => break Err(anyhow!("the connection broke off")),
                    Ok(Some(Ok(message))) => message,
                };
                if let Message::Text(text) = message
                    && let Ok(message) = serde_json::from_str::<ClientJsonRpcMessage>(&text)
                {
                    sending = Some(Box::pin(server.send(message)));
                }
            }
            message = server.receive() => {
                let Some(message) = message else {
                    break Err(anyhow!("the server has ended"));
                };
                let text = serde_json::to_string(&message)?;
                if to_chat.send(Message::text(text)).await.is_err() {
                    break Err(anyhow!("the connection broke off"));
                }
            }
        }
    };
    let _ = timeout(Duration::from_secs(1), to_chat.close()).await;
    end
}
