//! Keeps a connection to llama-chat for each server, and passes the messages of MCP on. The server
//! runs as long as its connection.

use std::{
    collections::{BTreeMap, HashMap},
    env,
    ffi::OsString,
    fmt::{self, Display},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use http::{HeaderName, HeaderValue, StatusCode, header::AUTHORIZATION};
use rmcp::{
    RoleClient,
    model::ClientJsonRpcMessage,
    transport::{
        IntoTransport, StreamableHttpClientTransport, TokioChildProcess, Transport,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use tokio::{
    io::{DuplexStream, duplex},
    net::TcpStream,
    process::Command,
    signal,
    task::JoinHandle,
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
/// Of the connection to a server inside of this program.
const BUFFER: usize = 1 << 16;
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

/// How a server is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Starting,
    Connected,
    /// The next attempt comes by itself. Why, and the seconds until then.
    Waiting(String, u64),
    /// It is not tried again.
    Refused(&'static str),
}

impl Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Starting => write!(f, "starting"),
            Self::Connected => write!(f, "connected"),
            Self::Waiting(reason, secs) => write!(f, "{reason}. Trying again in {secs} s"),
            Self::Refused(reason) => write!(f, "{reason}"),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Starts a server inside of this program, which gets one end of its connection. It has to end when
/// the other one is gone.
pub type Start = Arc<dyn Fn(DuplexStream) + Send + Sync>;

/// Where a server comes from.
#[derive(Clone)]
pub enum Source {
    Configured(How),
    Inside(Start),
}

impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Configured(a), Self::Configured(b)) => a == b,
            (Self::Inside(a), Self::Inside(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl From<How> for Source {
    fn from(how: How) -> Self {
        Self::Configured(how)
    }
}

/// Says how a server is doing.
#[derive(Clone)]
struct Report {
    name: String,
    status: Arc<Mutex<Status>>,
    path: Option<OsString>,
}

impl Report {
    fn say(&self, status: Status) {
        println!("{}: {status}", self.name);
        *lock(&self.status) = status;
    }
}

struct Running {
    source: Source,
    stop: CancellationToken,
    status: Arc<Mutex<Status>>,
    task: JoinHandle<()>,
}

/// The servers that are connected, or try to be.
pub struct Relay {
    login: Login,
    /// Where programs are.
    path: Option<OsString>,
    servers: Mutex<BTreeMap<String, Running>>,
    tasks: TaskTracker,
}

impl Relay {
    /// Programs are looked up in `path`, in the format of the variable `PATH`.
    #[must_use]
    pub fn new(login: Login, path: Option<OsString>) -> Self {
        Self {
            login,
            path,
            servers: Mutex::default(),
            tasks: TaskTracker::new(),
        }
    }

    /// Makes these the servers. Those that stay the same are not disturbed. Needs a runtime.
    pub fn set(&self, mut wanted: BTreeMap<String, Source>) {
        let mut servers = lock(&self.servers);
        let mut ending = BTreeMap::new();
        let old = std::mem::take(&mut *servers);
        for (name, running) in old {
            if wanted.get(&name) == Some(&running.source) {
                wanted.remove(&name);
                servers.insert(name, running);
            } else {
                running.stop.cancel();
                ending.insert(name, running.task);
            }
        }
        for (name, source) in wanted {
            let stop = CancellationToken::new();
            let status = Arc::new(Mutex::new(Status::Starting));
            let report = Report {
                name: name.clone(),
                status: Arc::clone(&status),
                path: self.path.clone(),
            };
            let before = ending.remove(&name);
            let work = keep(self.login.clone(), report, source.clone(), stop.clone());
            let task = self.tasks.spawn(async {
                // Two of the same app can disturb each other.
                if let Some(before) = before {
                    let _ = before.await;
                }
                work.await;
            });
            let running = Running {
                source,
                stop,
                status,
                task,
            };
            servers.insert(name, running);
        }
    }

    pub fn status(&self) -> BTreeMap<String, Status> {
        lock(&self.servers)
            .iter()
            .map(|(name, running)| (name.clone(), lock(&running.status).clone()))
            .collect()
    }

    /// Returns when nothing runs any more, which is never as long as [`Self::set`] can add some.
    async fn ended(&self) {
        self.tasks.close();
        self.tasks.wait().await;
    }

    /// Ends all servers properly.
    pub async fn stop(&self) {
        self.set(BTreeMap::new());
        self.ended().await;
    }
}

/// Runs until the user ends it, or no server can be connected any more.
///
/// # Errors
///
/// When no server can be connected any more.
pub async fn run(login: Login, servers: BTreeMap<String, How>) -> Result<()> {
    println!("Connecting {:?} to {}", login.name, login.url);
    let relay = Relay::new(login, env::var_os("PATH"));
    relay.set(
        servers
            .into_iter()
            .map(|(name, how)| (name, how.into()))
            .collect(),
    );
    tokio::select! {
        () = relay.ended() => bail!("nothing is connected any more"),
        () = asked_to_stop() => {}
    }
    println!("Stopping");
    relay.stop().await;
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

/// Connects a server again and again.
async fn keep(login: Login, report: Report, source: Source, stop: CancellationToken) {
    let mut wait = FIRST_WAIT;
    while !stop.is_cancelled() {
        let begin = Instant::now();
        let connected = tokio::select! {
            connected = connect(&login, &report.name) => connected,
            () = stop.cancelled() => return,
        };
        let error = match connected {
            Ok(socket) => match &source {
                Source::Configured(how) => serve(&report, how, socket, &stop).await,
                Source::Inside(start) => {
                    let (here, there) = duplex(BUFFER);
                    start(there);
                    report.say(Status::Connected);
                    let mut server = IntoTransport::<RoleClient, _, _>::into_transport(here);
                    pass_on(&mut server, socket, &stop).await
                }
            },
            Err(Refused::ForGood(reason)) => {
                report.say(Status::Refused(reason));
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
        report.say(Status::Waiting(reason, wait.as_secs()));
        tokio::select! {
            () = sleep(wait) => {}
            () = stop.cancelled() => return,
        }
        *lock(&report.status) = Status::Starting;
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

async fn serve(report: &Report, how: &How, socket: Socket, stop: &CancellationToken) -> Result<()> {
    match how {
        How::Command {
            command,
            args,
            env: variables,
        } => {
            let here = env::current_dir().unwrap_or_default();
            let found = which::which_in(command, report.path.as_ref(), here)
                .with_context(|| format!("the program {command:?} was not found"))?;
            let mut program = Command::new(found);
            if let Some(path) = &report.path {
                program.env("PATH", path);
            }
            program.args(args).envs(variables);
            // An app without a terminal would open one for each server.
            #[cfg(windows)]
            if !std::io::IsTerminal::is_terminal(&std::io::stderr()) {
                const CREATE_NO_WINDOW: u32 = 0x0800_0000;
                program.creation_flags(CREATE_NO_WINDOW);
            }
            // What it says about itself goes to the terminal.
            let (mut server, _) = TokioChildProcess::builder(program)
                .max_line_length(MAX_MESSAGE)
                .spawn()
                .with_context(|| format!("cannot start {command:?}"))?;
            report.say(Status::Connected);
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
            report.say(Status::Connected);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing listens there, so all servers wait for the next attempt.
    fn relay() -> Relay {
        let login = Login {
            url: "http://127.0.0.1:1/".into(),
            token: "t".into(),
            name: "pc".into(),
        };
        Relay::new(login, None)
    }

    fn servers(all: &[(&str, &str)]) -> BTreeMap<String, Source> {
        let all = all.iter();
        all.map(|(name, url)| ((*name).to_owned(), How::address((*url).to_owned()).into()))
            .collect()
    }

    fn token(relay: &Relay, name: &str) -> CancellationToken {
        lock(&relay.servers)[name].stop.clone()
    }

    #[tokio::test]
    async fn only_changed_servers_start_again() {
        let relay = relay();
        relay.set(servers(&[
            ("a", "http://a"),
            ("b", "http://b"),
            ("c", "http://c"),
        ]));
        let [a, b, c] = ["a", "b", "c"].map(|name| token(&relay, name));
        relay.set(servers(&[("a", "http://a"), ("b", "http://other")]));
        assert!(!a.is_cancelled() && b.is_cancelled() && c.is_cancelled());
        assert!(!token(&relay, "b").is_cancelled());
        assert_eq!(relay.status().into_keys().collect::<Vec<_>>(), ["a", "b"]);
        timeout(Duration::from_secs(5), relay.stop()).await.unwrap();
        assert!(a.is_cancelled() && relay.status().is_empty());
    }

    #[tokio::test]
    async fn says_why_a_server_waits() {
        let relay = relay();
        relay.set(servers(&[("a", "http://a")]));
        let waits = async {
            loop {
                if let Status::Waiting(reason, _) = &relay.status()["a"] {
                    break reason.clone();
                }
                sleep(Duration::from_millis(5)).await;
            }
        };
        let reason = timeout(Duration::from_secs(5), waits).await.unwrap();
        assert!(reason.contains("cannot reach llama-chat"), "{reason}");
        // After stopping, it can begin again.
        relay.stop().await;
        relay.set(servers(&[("a", "http://a")]));
        assert_eq!(relay.status().len(), 1);
        relay.stop().await;
    }
}
