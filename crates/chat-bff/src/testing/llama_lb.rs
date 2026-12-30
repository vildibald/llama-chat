//! The part of llama-lb that this server uses.

use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Json, Router,
    body::Body,
    extract::{FromRequest, Multipart, Path, Request, State},
    http::{HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc};
use tokio_stream::wrappers::ReceiverStream;

/// The token of a login. Must never reach the browser.
pub const TOKEN: &str = "token-of-llama-lb";
/// Every API key begins with this.
pub const KEY: &str = "sk-llb-";

/// An answer of a model.
pub struct Reply {
    pub status: StatusCode,
    pub body: String,
    pub then: Then,
}

/// What happens after the body of a [`Reply`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Then {
    End,
    /// The model goes on without saying anything, until the client leaves.
    Hang,
    /// The connection breaks.
    Break,
}

/// A request to a model.
pub struct Asked {
    pub path: String,
    /// `x-session-affinity`.
    pub session: String,
    pub body: Value,
}

/// A request for pictures or a video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub path: String,
    /// JSON, or the texts of a form.
    pub fields: Value,
    /// Name, type and content.
    pub files: Vec<(String, String, Vec<u8>)>,
}

/// What the media endpoints answer.
#[derive(Default)]
pub struct Media {
    pub made: Vec<Made>,
    /// The answer to every request for pictures. Without one, it never comes.
    pub pictures: Option<(StatusCode, Value)>,
    /// How many requests for pictures work, if not all.
    pub working: Option<usize>,
    /// The answer to the start of a video.
    pub start: Option<(StatusCode, Value)>,
    /// The states of a video, one after the other. The last one stays.
    pub states: VecDeque<(StatusCode, Value)>,
    pub file: Option<(StatusCode, Vec<u8>)>,
    /// The ids of cancelled videos.
    pub cancelled: Vec<String>,
}

#[derive(Default)]
pub struct Inner {
    pub media: Media,
    /// The user who logs in.
    pub id: i64,
    pub username: String,
    pub role: &'static str,
    /// The keys: id, enabled and the end.
    pub keys: Vec<Value>,
    /// How many keys were made.
    pub made: usize,
    /// The code of the refusal of ID tokens.
    pub refusal: Option<&'static str>,
    /// The status for every request.
    pub broken: Option<StatusCode>,
    /// `X-Forwarded-For` of the last login.
    pub forwarded_for: String,
    /// ID tokens that were exchanged.
    pub id_tokens: Vec<String>,
    /// The list of models, in place of one that tells the key.
    pub models: Option<Value>,
    /// The next answers of models.
    pub replies: VecDeque<Reply>,
    pub asked: Vec<Asked>,
}

type Shared = Arc<Mutex<Inner>>;

pub struct LlamaLbMock {
    pub url: String,
    inner: Shared,
    /// A client left during [`Then::Hang`].
    pub left: Arc<Notify>,
}

impl LlamaLbMock {
    pub async fn start() -> Self {
        let inner = Shared::default();
        {
            let mut inner = inner.lock().unwrap();
            (inner.id, inner.username) = (7, "ana".into());
            inner.role = "standard";
        }
        let left = Arc::new(Notify::new());
        let models_app = Router::new()
            .route("/v1/responses", post(ask))
            .route("/v1/chat/completions", post(ask))
            .route("/v1/images/generations", post(pictures))
            .route("/v1/images/edits", post(pictures))
            .with_state((Arc::clone(&inner), Arc::clone(&left)));
        let app = Router::new()
            .route("/admin/api/login", post(login))
            .route("/admin/api/oidc-token", post(exchange))
            .route("/admin/api/me", get(me))
            .route("/admin/api/my/keys", get(keys).post(create))
            .route("/admin/api/my/keys/{id}", delete(remove))
            .route("/v1/models", get(models))
            .route("/v1/videos", post(start_video))
            .route("/v1/videos/{id}", get(video).delete(cancel_video))
            .route("/v1/videos/{id}/content", get(video_file))
            .with_state(Arc::clone(&inner))
            .merge(models_app);
        let url = super::spawn(app).await;
        Self { url, inner, left }
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }
}

fn token() -> Response {
    Json(json!({"username": "x", "role": "standard", "token": TOKEN})).into_response()
}

async fn login(
    State(inner): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let mut inner = inner.lock().unwrap();
    let forwarded_for = headers["x-forwarded-for"].to_str().unwrap();
    forwarded_for.clone_into(&mut inner.forwarded_for);
    if let Some(status) = inner.broken {
        return status.into_response();
    }
    drop(inner);
    match body["password"].as_str().unwrap() {
        "right" => token(),
        // The name and the key of an API key.
        "key" => Json(json!({"redirect": "../usage/"})).into_response(),
        _ => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn exchange(State(inner): State<Shared>, Json(body): Json<Value>) -> Response {
    let mut inner = inner.lock().unwrap();
    let id_token = body["id_token"].as_str().unwrap().to_owned();
    inner.id_tokens.push(id_token);
    if let Some(status) = inner.broken {
        return status.into_response();
    }
    let refusal = inner.refusal;
    drop(inner);
    refusal.map_or_else(token, |code| {
        (
            StatusCode::FORBIDDEN,
            Json(json!({"error": "no", "code": code})),
        )
            .into_response()
    })
}

/// The error for a request without the token.
fn check(headers: &HeaderMap) -> Result<(), StatusCode> {
    let is_allowed = headers["authorization"] == format!("Bearer {TOKEN}");
    is_allowed.then_some(()).ok_or(StatusCode::UNAUTHORIZED)
}

async fn me(State(inner): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    check(&headers)?;
    let inner = inner.lock().unwrap();
    let me = json!({"id": inner.id, "username": inner.username, "role": inner.role});
    drop(inner);
    Ok(Json(me))
}

async fn keys(State(inner): State<Shared>, headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    check(&headers)?;
    Ok(Json(json!({"items": inner.lock().unwrap().keys})))
}

async fn create(
    State(inner): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), StatusCode> {
    check(&headers)?;
    assert_eq!(body, json!({"name": "llama-chat"}));
    let id = {
        let mut inner = inner.lock().unwrap();
        inner.made += 1;
        let id = format!("k{}", inner.made);
        let key = json!({"id": id, "enabled": true, "expires_at": null});
        inner.keys.push(key);
        id
    };
    let key = format!("{KEY}{id}");
    Ok((StatusCode::CREATED, Json(json!({"id": id, "key": key}))))
}

async fn remove(
    State(inner): State<Shared>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    check(&headers)?;
    inner.lock().unwrap().keys.retain(|key| key["id"] != *id);
    Ok(StatusCode::NO_CONTENT)
}

/// Tells which key it was asked with.
async fn models(State(inner): State<Shared>, headers: HeaderMap) -> Response {
    let inner = inner.lock().unwrap();
    if let Some(status) = inner.broken {
        return status.into_response();
    }
    let bearer = headers["authorization"].to_str().unwrap();
    let id = bearer.strip_prefix(&format!("Bearer {KEY}")).unwrap();
    let is_valid = |key: &Value| key["id"] == id && key["enabled"] == true;
    let is_known = inner.keys.iter().any(is_valid);
    let models = inner.models.clone();
    drop(inner);
    if !is_known {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let own = || json!({"object": "list", "data": [{"id": format!("model-of-{id}")}]});
    Json(models.unwrap_or_else(own)).into_response()
}

async fn note(inner: &Shared, request: Request) {
    let path = request.uri().path().to_owned();
    let kind = request.headers()["content-type"].to_str().unwrap();
    assert!(
        request.headers()["authorization"]
            .to_str()
            .unwrap()
            .contains(KEY)
    );
    let (mut fields, mut files) = (json!({}), Vec::new());
    if kind == "application/json" {
        fields = Json::from_request(request, &()).await.unwrap().0;
    } else {
        let mut form = Multipart::from_request(request, &()).await.unwrap();
        while let Some(field) = form.next_field().await.unwrap() {
            let name = field.name().unwrap().to_owned();
            if let Some(mime) = field.content_type().map(str::to_owned) {
                files.push((name, mime, field.bytes().await.unwrap().to_vec()));
            } else {
                fields[name] = field.text().await.unwrap().into();
            }
        }
    }
    let made = Made {
        path,
        fields,
        files,
    };
    inner.lock().unwrap().media.made.push(made);
}

struct Left(Arc<Notify>);

impl Drop for Left {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

async fn pictures(
    State((inner, left)): State<(Shared, Arc<Notify>)>,
    request: Request,
) -> Response {
    note(&inner, request).await;
    let (answer, is_over) = {
        let media = &inner.lock().unwrap().media;
        let is_over = media.working.is_some_and(|count| media.made.len() > count);
        (media.pictures.clone(), is_over)
    };
    if is_over {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let Some((status, body)) = answer else {
        let _left = Left(left);
        return std::future::pending().await;
    };
    (status, Json(body)).into_response()
}

async fn start_video(State(inner): State<Shared>, request: Request) -> Response {
    note(&inner, request).await;
    let answer = inner.lock().unwrap().media.start.clone();
    let queued = || (StatusCode::OK, json!({"id": "video_1", "status": "queued"}));
    let (status, body) = answer.unwrap_or_else(queued);
    (status, Json(body)).into_response()
}

async fn video(State(inner): State<Shared>, Path(id): Path<String>) -> Response {
    assert_eq!(id, "video_1");
    let mut inner = inner.lock().unwrap();
    let states = &mut inner.media.states;
    let next = if states.len() > 1 {
        states.pop_front()
    } else {
        states.front().cloned()
    };
    drop(inner);
    let running = || (StatusCode::OK, json!({"status": "in_progress"}));
    let (code, body) = next.unwrap_or_else(running);
    (code, Json(body)).into_response()
}

async fn cancel_video(State(inner): State<Shared>, Path(id): Path<String>) -> Json<Value> {
    inner.lock().unwrap().media.cancelled.push(id);
    Json(json!({"deleted": true}))
}

async fn video_file(State(inner): State<Shared>) -> Response {
    let file = inner.lock().unwrap().media.file.clone();
    file.unwrap().into_response()
}

/// Sends the next reply in pieces of a few bytes.
async fn ask(
    State((inner, left)): State<(Shared, Arc<Notify>)>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let reply = {
        let mut inner = inner.lock().unwrap();
        inner.asked.push(Asked {
            path: uri.path().to_owned(),
            session: headers["x-session-affinity"].to_str().unwrap().to_owned(),
            body,
        });
        inner.replies.pop_front().expect("no reply is left")
    };
    let (chunks, received) = mpsc::channel::<io::Result<Vec<u8>>>(1);
    tokio::spawn(async move {
        for chunk in reply.body.as_bytes().chunks(7) {
            let _ = chunks.send(Ok(chunk.to_vec())).await;
        }
        match reply.then {
            Then::End => {}
            Then::Hang => {
                chunks.closed().await;
                left.notify_one();
            }
            Then::Break => {
                let _ = chunks.send(Err(io::Error::other("broken"))).await;
            }
        }
    });
    (
        reply.status,
        Body::from_stream(ReceiverStream::new(received)),
    )
        .into_response()
}
