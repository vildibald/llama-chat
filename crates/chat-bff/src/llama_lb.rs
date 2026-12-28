//! Requests to llama-lb.

use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use reqwest::{
    Method, RequestBuilder, Response, StatusCode,
    multipart::{Form, Part},
    redirect::Policy,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::{auth::Failure, config::Secret, tools::File};

const TIMEOUT: Duration = Duration::from_secs(15);

/// How long a stream may be silent. llama-lb gives up on a backend after 10 minutes by default, and
/// its error says more.
const SILENCE: Duration = Duration::from_mins(11);

/// The name of the API keys that this server makes.
const KEY_NAME: &str = "llama-chat";

pub struct LlamaLb {
    url: String,
    http: reqwest::Client,
    /// For answers of models, which can take as long as they need.
    streams: reqwest::Client,
}

/// A user of llama-lb.
#[derive(Debug, Deserialize)]
pub struct Me {
    pub id: i64,
    pub username: String,
    /// `admin` or `standard`.
    pub role: String,
}

/// An API key, without the key itself.
#[derive(Debug, Deserialize)]
pub struct KeyInfo {
    pub id: String,
    pub enabled: bool,
    /// Unix milliseconds.
    pub expires_at: Option<i64>,
}

/// The only copy of a new API key.
#[derive(Debug, Deserialize)]
pub struct NewKey {
    pub id: String,
    pub key: Secret,
}

/// Why a request with the API key of a user failed.
#[derive(Debug)]
pub enum KeyError {
    /// llama-lb does not take the key any more.
    Refused,
    Other(anyhow::Error),
}

/// Why a model gives no answer.
#[derive(Debug)]
pub enum AskError {
    /// llama-lb does not take the key any more.
    Refused,
    /// The model, or the video.
    NotFound,
    /// All slots are in use.
    Busy,
    /// With the message of llama-lb or the engine, which can be empty.
    Other(String),
}

impl LlamaLb {
    pub fn new(url: &str) -> Result<Self> {
        Ok(Self {
            url: url.trim_end_matches('/').to_owned(),
            http: reqwest::Client::builder()
                .timeout(TIMEOUT)
                // The credentials in these requests are for the configured server only.
                .redirect(Policy::none())
                .build()
                .context("creating the HTTP client for llama-lb")?,
            streams: reqwest::Client::builder()
                .connect_timeout(TIMEOUT)
                .read_timeout(SILENCE)
                .redirect(Policy::none())
                .build()
                .context("creating the HTTP client for answers")?,
        })
    }

    /// Changes a password into a token. `forwarded_for` lets llama-lb count failed logins for each
    /// client on its own.
    pub async fn login(
        &self,
        username: &str,
        password: &Secret,
        forwarded_for: &str,
    ) -> Result<Secret, Failure> {
        let body = json!({"username": username, "password": password.expose()});
        let request = self.http.post(self.at("/admin/api/login"));
        let request = request.header("x-forwarded-for", forwarded_for).json(&body);
        let response = send(request).await?;
        match response.status() {
            StatusCode::OK => {
                // Without a token, this was the name of an API key and the key itself.
                let answer: Token = read(response).await?;
                answer.token.ok_or(Failure::WrongPassword)
            }
            StatusCode::UNAUTHORIZED => Err(Failure::WrongPassword),
            StatusCode::TOO_MANY_REQUESTS => Err(Failure::TooManyAttempts),
            _ => Err(unexpected(response).await.into()),
        }
    }

    /// Changes an ID token of the single sign-on into a token.
    pub async fn exchange(&self, id_token: &Secret) -> Result<Secret, Failure> {
        #[derive(Deserialize)]
        struct Refusal {
            code: Option<String>,
        }
        let body = json!({"id_token": id_token.expose()});
        let request = self.http.post(self.at("/admin/api/oidc-token")).json(&body);
        let response = send(request).await?;
        match response.status() {
            StatusCode::OK => {
                let answer: Token = read(response).await?;
                let token = answer.token.context("llama-lb returned no token")?;
                Ok(token)
            }
            StatusCode::FORBIDDEN => {
                let refusal: Refusal = read(response).await?;
                Err(match refusal.code.as_deref() {
                    Some("no-role") => Failure::NoRole,
                    Some("name-taken") => Failure::NameTaken,
                    Some("bad-name") => Failure::BadName,
                    Some("disabled") => Failure::Disabled,
                    other => anyhow!("llama-lb refused the login with the code {other:?}").into(),
                })
            }
            StatusCode::BAD_GATEWAY => {
                tracing::error!("llama-lb cannot reach the single sign-on provider");
                Err(Failure::Unavailable)
            }
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => Err(anyhow!(
                "llama-lb does not accept logins from here; it needs this client in oidc.token_clients"
            )
            .into()),
            _ => Err(unexpected(response).await.into()),
        }
    }

    pub async fn me(&self, token: &Secret) -> Result<Me> {
        let request = self.http.get(self.at("/admin/api/me"));
        answer(request.bearer_auth(token.expose())).await
    }

    pub async fn keys(&self, token: &Secret) -> Result<Vec<KeyInfo>> {
        #[derive(Deserialize)]
        struct Keys {
            items: Vec<KeyInfo>,
        }
        let request = self.http.get(self.at("/admin/api/my/keys"));
        let keys: Keys = answer(request.bearer_auth(token.expose())).await?;
        Ok(keys.items)
    }

    pub async fn create_key(&self, token: &Secret) -> Result<NewKey> {
        let request = self.http.post(self.at("/admin/api/my/keys"));
        let request = request.bearer_auth(token.expose());
        answer(request.json(&json!({"name": KEY_NAME}))).await
    }

    pub async fn delete_key(&self, token: &Secret, id: &str) -> Result<()> {
        let request = self
            .http
            .delete(self.at(&format!("/admin/api/my/keys/{id}")));
        let response = send(request.bearer_auth(token.expose())).await?;
        if response.status().is_success() {
            return Ok(());
        }
        Err(unexpected(response).await)
    }

    /// The models that an API key may use, as llama-lb lists them.
    pub async fn models(&self, key: &Secret) -> Result<Value, KeyError> {
        let request = self.http.get(self.at("/v1/models"));
        let response = send(request.bearer_auth(key.expose())).await?;
        match response.status() {
            StatusCode::OK => Ok(read(response).await?),
            StatusCode::UNAUTHORIZED => Err(KeyError::Refused),
            _ => Err(unexpected(response).await.into()),
        }
    }

    /// Asks a model. With the id of the conversation, llama-lb stays with the backend that knows it.
    pub async fn ask(
        &self,
        key: &Secret,
        path: &str,
        conversation: &str,
        body: &Value,
    ) -> Result<Response, AskError> {
        let request = self.streams.post(self.at(path)).bearer_auth(key.expose());
        let request = request
            .header("x-session-affinity", conversation)
            .json(body);
        checked(path, request).await
    }

    /// Asks a model for pictures or a video. Files make the request a form.
    pub async fn make(
        &self,
        key: &Secret,
        path: &str,
        fields: Map<String, Value>,
        files: Vec<(&'static str, File)>,
    ) -> Result<Response, AskError> {
        let request = self.streams.post(self.at(path)).bearer_auth(key.expose());
        if files.is_empty() {
            return checked(path, request.json(&fields)).await;
        }
        let mut form = Form::new();
        for (name, value) in fields {
            let text = value.as_str().map(str::to_owned);
            form = form.text(name, text.unwrap_or_else(|| value.to_string()));
        }
        for (name, file) in files {
            let part = Part::bytes(file.content).file_name(file.name);
            let part = part.mime_str(&file.mime);
            form = form.part(
                name,
                part.map_err(|error| AskError::Other(error.to_string()))?,
            );
        }
        checked(path, request.multipart(form)).await
    }

    /// The state of a video. The id has to be plain, see [`crate::media`].
    pub async fn video(&self, key: &Secret, id: &str) -> Result<Value, AskError> {
        let path = format!("/v1/videos/{id}");
        let request = self.http.get(self.at(&path)).bearer_auth(key.expose());
        let response = checked(&path, request).await?;
        read(response).await.map_err(|error| {
            tracing::warn!("{error:#}");
            AskError::Other(String::new())
        })
    }

    pub async fn video_file(&self, key: &Secret, id: &str) -> Result<Response, AskError> {
        let path = format!("/v1/videos/{id}/content");
        let request = self.streams.get(self.at(&path)).bearer_auth(key.expose());
        checked(&path, request).await
    }

    /// Stops a video, or deletes a finished one.
    pub async fn cancel_video(&self, key: &Secret, id: &str) -> Result<(), AskError> {
        let path = format!("/v1/videos/{id}");
        let request = self.http.request(Method::DELETE, self.at(&path));
        checked(&path, request.bearer_auth(key.expose())).await?;
        Ok(())
    }

    fn at(&self, path: &str) -> String {
        format!("{}{path}", self.url)
    }
}

impl From<anyhow::Error> for KeyError {
    fn from(error: anyhow::Error) -> Self {
        Self::Other(error)
    }
}

#[derive(Deserialize)]
struct Token {
    token: Option<Secret>,
}

async fn send(request: RequestBuilder) -> Result<Response> {
    request.send().await.context("asking llama-lb")
}

/// Sends a request to a model. Only a success is an answer.
async fn checked(path: &str, request: RequestBuilder) -> Result<Response, AskError> {
    let response = send(request).await.map_err(|error| {
        tracing::error!("{error:#}");
        AskError::Other(String::new())
    })?;
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::UNAUTHORIZED => Err(AskError::Refused),
        StatusCode::NOT_FOUND | StatusCode::GONE => Err(AskError::NotFound),
        StatusCode::TOO_MANY_REQUESTS => Err(AskError::Busy),
        status => {
            let text = response.text().await.unwrap_or_default();
            let body: Value = serde_json::from_str(&text).unwrap_or_default();
            let message = body["error"]["message"].as_str().unwrap_or_default();
            tracing::warn!("llama-lb answered {path} with {status}: {message}");
            Err(AskError::Other(message.to_owned()))
        }
    }
}

/// The body of an answer, or None if it is longer than allowed.
pub async fn read_up_to(mut response: Response, limit: usize) -> Result<Option<Vec<u8>>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.context("reading from llama-lb")? {
        if body.len() + chunk.len() > limit {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

async fn answer<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let response = send(request).await?;
    if response.status().is_success() {
        return read(response).await;
    }
    Err(unexpected(response).await)
}

async fn read<T: DeserializeOwned>(response: Response) -> Result<T> {
    // The error does not quote the body, which can have a token in it.
    response
        .json()
        .await
        .context("reading the answer of llama-lb")
}

/// Errors of llama-lb have no secrets in them.
async fn unexpected(response: Response) -> anyhow::Error {
    let status = response.status();
    let path = response.url().path().to_owned();
    let text = response.text().await.unwrap_or_default();
    let text: String = text.chars().take(300).collect();
    anyhow!("llama-lb answered {path} with {status}: {text}")
}
