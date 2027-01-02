//! Login, logout, and the checks that requests to the API have to pass.

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, PoisonError},
};

use axum::{
    Extension, Json, Router,
    extract::{ConnectInfo, Query, Request, State, rejection::QueryRejection},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{AppendHeaders, IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    config::Secret,
    db::{User, now_ms, random_id},
    keys,
    oidc::{Callback, ForApp, LOGIN_SECS, Pending, Provider},
    state::App,
};

const SESSION_COOKIE: &str = "llama_chat_session";
/// Keeps a login at the provider until the browser comes back.
const PENDING_COOKIE: &str = "llama_chat_oidc";

/// Why a request failed. The web page has a text for each code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// llama-lb or the provider cannot be reached or does not work.
    Unavailable,
    /// The answer of the provider is wrong; the log says why.
    Failed,
    /// The login took too long, or was begun in another browser.
    Expired,
    WrongPassword,
    TooManyAttempts,
    NoRole,
    /// llama-lb has a user with this name who still has a password.
    NameTaken,
    BadName,
    Disabled,
    /// Someone has disabled the API key of this user in llama-lb.
    KeyDisabled,
    NotLoggedIn,
    /// A change without the header that other sites cannot send.
    MissingHeader,
    /// It does not exist, or belongs to someone else.
    NotFound,
    /// Only for admins of llama-lb.
    NotAdmin,
    BadRequest,
    /// The conversation gets an answer already.
    Answering,
    ModelNotFound,
    /// The pictures of a message are too large together.
    TooLarge,
    /// A file is not a PNG, JPEG or WebP.
    NotAPicture,
    /// A document has no text for a model. With its name and the reason, for the user.
    UnreadableFile(String),
    TooManyFiles,
    /// The user has to delete something before there can be more files.
    StorageFull,
    /// The user has another computer with this name.
    ComputerExists,
    TooManyComputers,
    /// Or their text is too long together.
    TooManyNotes,
}

impl Failure {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Unavailable => "unavailable",
            Self::Failed => "failed",
            Self::Expired => "expired",
            Self::WrongPassword => "wrong-password",
            Self::TooManyAttempts => "too-many-attempts",
            Self::NoRole => "no-role",
            Self::NameTaken => "name-taken",
            Self::BadName => "bad-name",
            Self::Disabled => "disabled",
            Self::KeyDisabled => "key-disabled",
            Self::NotLoggedIn => "not-logged-in",
            Self::MissingHeader => "missing-header",
            Self::NotFound => "not-found",
            Self::NotAdmin => "not-admin",
            Self::BadRequest => "bad-request",
            Self::Answering => "answering",
            Self::ModelNotFound => "model-not-found",
            Self::TooLarge => "too-large",
            Self::NotAPicture => "not-a-picture",
            Self::UnreadableFile(_) => "unreadable-file",
            Self::TooManyFiles => "too-many-files",
            Self::StorageFull => "storage-full",
            Self::ComputerExists => "computer-exists",
            Self::TooManyComputers => "too-many-computers",
            Self::TooManyNotes => "too-many-notes",
        }
    }

    const fn status(&self) -> StatusCode {
        match self {
            Self::Unavailable => StatusCode::BAD_GATEWAY,
            Self::Failed | Self::Expired | Self::WrongPassword | Self::NotLoggedIn => {
                StatusCode::UNAUTHORIZED
            }
            Self::NotFound | Self::ModelNotFound => StatusCode::NOT_FOUND,
            Self::Answering | Self::ComputerExists => StatusCode::CONFLICT,
            Self::BadRequest | Self::TooManyFiles | Self::TooManyComputers | Self::TooManyNotes => {
                StatusCode::BAD_REQUEST
            }
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::NotAPicture | Self::UnreadableFile(_) => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
            Self::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            Self::NoRole
            | Self::NameTaken
            | Self::BadName
            | Self::Disabled
            | Self::KeyDisabled
            | Self::NotAdmin
            | Self::MissingHeader => StatusCode::FORBIDDEN,
        }
    }
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Self {
        tracing::error!("request failed: {error:#}");
        Self::Unavailable
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut body = json!({"error": self.code()});
        if let Self::UnreadableFile(reason) = &self {
            body["message"] = reason.as_str().into();
        }
        let body = Json(body);
        if self == Self::NotLoggedIn {
            let cookie = session_cookie("", 0);
            return (self.status(), [(header::SET_COOKIE, cookie)], body).into_response();
        }
        (self.status(), body).into_response()
    }
}

/// The user behind a request.
#[derive(Clone)]
pub struct Session {
    pub user: User,
    id: String,
}

/// What the desktop app adds to the address of the login.
#[derive(Deserialize)]
struct AppWaits {
    challenge: Option<String>,
    port: Option<u16>,
}

#[derive(Deserialize)]
struct Login {
    username: String,
    password: Secret,
}

/// How long the desktop app may take to fetch a login.
const FETCH_MS: i64 = 60 * 1000;

/// Logins that a browser has made for the desktop app, by the SHA-256 of their code.
#[derive(Default)]
pub struct AppLogins(Mutex<HashMap<Vec<u8>, AppLogin>>);

struct AppLogin {
    challenge: String,
    /// The cookie of the session.
    session: String,
    expires_at: i64,
}

impl AppLogins {
    /// Returns the code to fetch it with.
    fn add(&self, challenge: String, session: String) -> String {
        let code = random_id();
        let now = now_ms();
        let login = AppLogin {
            challenge,
            session,
            expires_at: now + FETCH_MS,
        };
        let mut logins = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        logins.retain(|_, login| login.expires_at > now);
        logins.insert(Sha256::digest(&code).to_vec(), login);
        drop(logins);
        code
    }

    /// The cookie of the session. A code works once, also if the verifier is wrong.
    fn take(&self, code: &str, verifier: &str) -> Option<String> {
        let mut logins = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let login = logins.remove(&Sha256::digest(code).to_vec());
        drop(logins);
        let login = login.filter(|login| login.expires_at > now_ms())?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
        (challenge == login.challenge).then_some(login.session)
    }
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    let protected = Router::new()
        .route("/auth/me", get(me))
        .route("/auth/logout", post(logout))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            require_session,
        ));
    Router::new()
        .route("/auth/options", get(options))
        .route("/auth/login", post(login))
        .route("/auth/oidc/login", get(oidc_login))
        .route("/auth/callback", get(oidc_callback))
        .route("/auth/app", post(app_login))
        .merge(protected)
        .layer(middleware::from_fn(guard))
}

/// Refuses changes that another site could have sent with the user's cookie, and keeps all answers
/// out of caches.
pub async fn guard(request: Request, next: Next) -> Response {
    let is_write = !matches!(*request.method(), Method::GET | Method::HEAD);
    // A browser asks this server before it lets another site send this header.
    let requested_with = request.headers().get("x-requested-with");
    let mut response = if is_write && requested_with.is_none_or(|value| value != "llama-chat") {
        Failure::MissingHeader.into_response()
    } else {
        next.run(request).await
    };
    let no_store = HeaderValue::from_static("no-store");
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, no_store);
    response
}

/// Lets a request pass only with a valid session.
pub async fn require_session(
    State(app): State<Arc<App>>,
    mut request: Request,
    next: Next,
) -> Result<Response, Failure> {
    let id = cookie(request.headers(), SESSION_COOKIE).ok_or(Failure::NotLoggedIn)?;
    let id = id.to_owned();
    let user = app.db.session_user(&id).await?;
    let user = user.ok_or(Failure::NotLoggedIn)?;
    request.extensions_mut().insert(Session { user, id });
    Ok(next.run(request).await)
}

/// Lets a request pass only for admins. It has to come after [`require_session`].
pub async fn require_admin(
    Extension(session): Extension<Session>,
    request: Request,
    next: Next,
) -> Result<Response, Failure> {
    if !session.user.is_admin {
        return Err(Failure::NotAdmin);
    }
    Ok(next.run(request).await)
}

/// Ends all sessions of a user whose API key does not work any more. The next login finds out
/// whether the user may have a new one.
pub async fn end_sessions(app: &App, user: &User) -> Failure {
    tracing::warn!(username = user.username, "the API key does not work");
    match app.db.end_sessions(user).await {
        Ok(()) => Failure::NotLoggedIn,
        Err(error) => error.into(),
    }
}

/// Which login the web page has to show.
async fn options(State(app): State<Arc<App>>) -> Json<Value> {
    let sso = app.oidc.as_ref().map(|provider| &provider.config.name);
    Json(json!({"sso": sso}))
}

async fn login(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(login): Json<Login>,
) -> Result<Response, Response> {
    if app.oidc.is_some() {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    let session = async {
        let client = forwarded_for(&headers, peer);
        let token = app
            .llama_lb
            .login(&login.username, &login.password, &client);
        sign_in(&app, token.await?).await
    };
    let cookie = session.await.map_err(IntoResponse::into_response)?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

/// The addresses that the request came through. llama-lb decides which of them it believes.
fn forwarded_for(headers: &HeaderMap, peer: SocketAddr) -> String {
    let known = headers.get_all("x-forwarded-for").iter();
    let known = known.filter_map(|value| value.to_str().ok());
    let peer = peer.ip().to_canonical().to_string();
    known.chain([peer.as_str()]).collect::<Vec<_>>().join(", ")
}

/// Sends the browser to the provider. With a challenge and a port, it logs in for the desktop app.
async fn oidc_login(
    State(app): State<Arc<App>>,
    for_app: Result<Query<AppWaits>, QueryRejection>,
) -> Response {
    let Some(provider) = &app.oidc else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let for_app = match for_app {
        Ok(Query(AppWaits {
            challenge: None,
            port: None,
        })) => None,
        Ok(Query(AppWaits {
            challenge: Some(challenge),
            port: Some(port),
        })) => Some(ForApp { challenge, port }),
        _ => return Failure::BadRequest.into_response(),
    };
    if for_app.as_ref().is_some_and(|waits| !waits.is_valid()) {
        return Failure::BadRequest.into_response();
    }
    let begun = async {
        let (url, pending) = provider.begin(for_app).await?;
        anyhow::Ok((url, pending.seal(&app.keys)?))
    };
    match begun.await {
        Ok((url, sealed)) => redirect(url.as_str(), &[pending_cookie(&sealed, LOGIN_SECS)]),
        Err(error) => {
            tracing::error!("the single sign-on provider is not available: {error:#}");
            failed(&Failure::Unavailable)
        }
    }
}

/// Where the provider sends the browser back to.
async fn oidc_callback(
    State(app): State<Arc<App>>,
    Query(callback): Query<Callback>,
    headers: HeaderMap,
) -> Response {
    let Some(provider) = &app.oidc else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let pending = cookie(&headers, PENDING_COOKIE);
    let Some(pending) = pending.and_then(|sealed| Pending::open(sealed, &app.keys)) else {
        return failed(&Failure::Expired);
    };
    let session = finish(&app, provider, callback, &pending).await;
    let Some(ForApp { challenge, port }) = pending.app else {
        return match session {
            Ok(session) => redirect("/", &[session, pending_cookie("", 0)]),
            Err(failure) => failed(&failure),
        };
    };
    // Always to this computer, so a link of someone else cannot bring them the login. The browser
    // itself gets no session.
    let (name, value) = match session {
        Ok(session) => ("code", app.waiting_logins.add(challenge, session)),
        Err(failure) => ("error", failure.code().to_owned()),
    };
    let to = format!("http://127.0.0.1:{port}/?{name}={value}");
    redirect(&to, &[pending_cookie("", 0)])
}

#[derive(Deserialize)]
struct Fetched {
    code: String,
    verifier: String,
}

/// Gives the desktop app the session that a browser has begun for it.
async fn app_login(
    State(app): State<Arc<App>>,
    Json(Fetched { code, verifier }): Json<Fetched>,
) -> Result<Response, Failure> {
    let session = app.waiting_logins.take(&code, &verifier);
    let session = session.ok_or(Failure::Expired)?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, session)]).into_response())
}

/// The cookie of the new session.
async fn finish(
    app: &Arc<App>,
    provider: &Provider,
    callback: Callback,
    pending: &Pending,
) -> Result<String, Failure> {
    let id_token = provider.finish(pending, callback).await.map_err(|error| {
        tracing::error!("single sign-on failed: {error:#}");
        Failure::Failed
    })?;
    sign_in(app, app.llama_lb.exchange(&id_token).await?).await
}

/// Begins a session for the user of a token from llama-lb, which is not needed after that. Returns
/// the cookie.
async fn sign_in(app: &Arc<App>, token: Secret) -> Result<String, Failure> {
    let app = Arc::clone(app);
    // On its own, so that a new API key is also saved when the browser goes away.
    let task = tokio::spawn(async move {
        let me = app.llama_lb.me(&token).await?;
        let user = app.db.ensure_user(me.id, &me.username).await?;
        app.db.set_admin(user, me.role == "admin").await?;
        keys::provision(&app, &token, user).await?;
        let id = random_id();
        let expires_at = now_ms() + app.session_secs * 1000;
        app.db.add_session(&id, user, expires_at).await?;
        tracing::info!(username = me.username, "login");
        Ok(session_cookie(&id, app.session_secs))
    });
    task.await.map_err(anyhow::Error::from)?
}

/// `memory`: whether this server has one.
async fn me(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Json<Value> {
    Json(json!({"username": user.username, "admin": user.is_admin, "memory": app.memory}))
}

/// Ends the session here, not the one at the provider.
async fn logout(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, Failure> {
    app.db.end_session(&session.id).await?;
    let cookie = session_cookie("", 0);
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

/// Back to the web page, which says what went wrong.
fn failed(failure: &Failure) -> Response {
    let to = format!("/?login_error={}", failure.code());
    redirect(&to, &[pending_cookie("", 0)])
}

fn redirect(to: &str, cookies: &[String]) -> Response {
    let cookies = cookies.iter().map(|cookie| (header::SET_COOKIE, cookie));
    (
        StatusCode::SEE_OTHER,
        [(header::LOCATION, to)],
        AppendHeaders(cookies.collect::<Vec<_>>()),
    )
        .into_response()
}

fn session_cookie(id: &str, max_age: i64) -> String {
    format!("{SESSION_COOKIE}={id}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age={max_age}")
}

/// `Lax` lets it through when the browser comes back from the site of the provider.
fn pending_cookie(value: &str, max_age: i64) -> String {
    format!(
        "{PENDING_COOKIE}={value}; Path=/auth; HttpOnly; Secure; SameSite=Lax; Max-Age={max_age}"
    )
}

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|cookie| cookie.trim().strip_prefix(name)?.strip_prefix('='))
}

#[cfg(test)]
mod tests;
