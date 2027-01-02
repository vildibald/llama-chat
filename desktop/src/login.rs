//! Logs in with the browser of the user, because the window has no passkeys and no password manager.
//! The browser brings back a code that only works together with a secret of this app.

use std::{
    io,
    net::Ipv4Addr,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, anyhow};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use url::Url;

/// As long as the server waits.
const PATIENCE: Duration = Duration::from_mins(10);
/// For one request of the browser.
const REQUEST: Duration = Duration::from_secs(5);
const MAX_REQUEST: usize = 16 << 10;

/// The login that is going on. A new one takes its place.
#[derive(Default)]
pub struct Logins(Mutex<CancellationToken>);

impl Logins {
    pub fn begin(&self) -> CancellationToken {
        let new = CancellationToken::new();
        let mut current = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::replace(&mut *current, new.clone()).cancel();
        new
    }
}

/// What the page fetches its session with.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Made {
    code: String,
    verifier: String,
}

/// What the browser brings back.
#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Code(String),
    /// For the page, which has a text for it.
    Error(String),
}

pub struct Login {
    listener: TcpListener,
    verifier: String,
}

impl Login {
    pub async fn begin() -> Result<Self> {
        let mut secret = [0; 32];
        getrandom::fill(&mut secret).map_err(|error| anyhow!("no random numbers: {error}"))?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await;
        Ok(Self {
            listener: listener.context("listening for the browser")?,
            verifier: URL_SAFE_NO_PAD.encode(secret),
        })
    }

    /// Where the browser has to go.
    pub fn address(&self, server: &Url) -> Result<Url> {
        let mut url = server.join("auth/oidc/login")?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier));
        let port = self.listener.local_addr()?.port().to_string();
        url.query_pairs_mut()
            .append_pair("challenge", &challenge)
            .append_pair("port", &port);
        Ok(url)
    }

    /// Waits for the browser. An error is a code of the server.
    pub async fn end(self, stop: CancellationToken) -> Result<Made, String> {
        let answer = async {
            loop {
                let Ok((stream, _)) = self.listener.accept().await else {
                    continue;
                };
                // Browsers also open connections that they do not use.
                if let Ok(Ok(Some(answer))) = timeout(REQUEST, talk(stream)).await {
                    return answer;
                }
            }
        };
        let answer = tokio::select! {
            answer = timeout(PATIENCE, answer) => answer.map_err(|_| "expired".to_owned())?,
            () = stop.cancelled() => return Err("cancelled-login".to_owned()),
        };
        match answer {
            Answer::Code(code) => Ok(Made {
                code,
                verifier: self.verifier,
            }),
            Answer::Error(error) => Err(error),
        }
    }
}

async fn talk(mut stream: TcpStream) -> io::Result<Option<Answer>> {
    let mut request = Vec::new();
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        if request.len() > MAX_REQUEST || stream.read_buf(&mut request).await? == 0 {
            return Ok(None);
        }
    }
    let answer = read(&String::from_utf8_lossy(&request));
    let (status, text) = match &answer {
        Some(Answer::Code(_)) => (
            "200 OK",
            "You are logged in. Close this tab and go back to the app.",
        ),
        Some(Answer::Error(_)) => (
            "200 OK",
            "The login did not work. The app says why. You can close this tab.",
        ),
        None => ("404 Not Found", "Nothing is here."),
    };
    let body = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"color-scheme\" \
         content=\"light dark\"><title>llama-chat</title><h1>llama-chat</h1><p>{text}</p></html>"
    );
    let length = body.len();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {length}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}"
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await?;
    Ok(answer)
}

fn read(request: &str) -> Option<Answer> {
    let target = request.strip_prefix("GET ")?.split(' ').next()?;
    let query = target.strip_prefix("/?")?;
    let mut pairs = url::form_urlencoded::parse(query.as_bytes());
    pairs.find_map(|(name, value)| match name.as_ref() {
        "code" => Some(Answer::Code(value.into_owned())),
        "error" => Some(Answer::Error(value.into_owned())),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use tauri::async_runtime::block_on;

    use super::*;

    async fn visit(port: u16, path: &str) -> String {
        let url = format!("http://127.0.0.1:{port}{path}");
        let response = reqwest::get(url).await.unwrap();
        response.text().await.unwrap()
    }

    #[test]
    fn takes_the_code_from_the_browser() {
        block_on(async {
            let login = Login::begin().await.unwrap();
            let server = Url::parse("https://chat.example.com/").unwrap();
            let address = login.address(&server).unwrap();
            let query: Vec<_> = address.query_pairs().into_owned().collect();
            assert_eq!(address.path(), "/auth/oidc/login");
            assert_eq!(query[0].1.len(), 43);
            assert!(!address.as_str().contains(&login.verifier));
            let port = query[1].1.parse().unwrap();
            let verifier = login.verifier.clone();
            let end = tauri::async_runtime::spawn(login.end(CancellationToken::new()));
            assert!(visit(port, "/favicon.ico").await.contains("Nothing"));
            assert!(visit(port, "/?code=abc").await.contains("logged in"));
            let code = "abc".to_owned();
            assert_eq!(end.await.unwrap(), Ok(Made { code, verifier }));
        });
    }

    #[test]
    fn passes_errors_on_and_ends_for_a_new_login() {
        let error = read("GET /?error=no-role HTTP/1.1\r\n\r\n");
        assert_eq!(error, Some(Answer::Error("no-role".to_owned())));
        assert_eq!(read("POST /?code=a HTTP/1.1\r\n\r\n"), None);
        block_on(async {
            let logins = Logins::default();
            let first = Login::begin().await.unwrap().end(logins.begin());
            logins.begin();
            assert_eq!(first.await, Err("cancelled-login".to_owned()));
        });
    }
}
