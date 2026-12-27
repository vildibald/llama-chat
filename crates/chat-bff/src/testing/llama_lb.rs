//! The part of llama-lb that this server uses.

use std::sync::{Arc, Mutex, MutexGuard};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::{Value, json};

/// The token of a login. Must never reach the browser.
pub const TOKEN: &str = "token-of-llama-lb";
/// Every API key begins with this.
pub const KEY: &str = "sk-llb-";

#[derive(Default)]
pub struct Inner {
    /// The user who logs in.
    pub id: i64,
    pub username: String,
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
}

type Shared = Arc<Mutex<Inner>>;

pub struct LlamaLbMock {
    pub url: String,
    inner: Shared,
}

impl LlamaLbMock {
    pub async fn start() -> Self {
        let inner = Shared::default();
        {
            let mut inner = inner.lock().unwrap();
            (inner.id, inner.username) = (7, "ana".into());
        }
        let app = Router::new()
            .route("/admin/api/login", post(login))
            .route("/admin/api/oidc-token", post(exchange))
            .route("/admin/api/me", get(me))
            .route("/admin/api/my/keys", get(keys).post(create))
            .route("/admin/api/my/keys/{id}", delete(remove))
            .route("/v1/models", get(models))
            .with_state(Arc::clone(&inner));
        let url = super::spawn(app).await;
        Self { url, inner }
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
    Ok(Json(json!({"id": inner.id, "username": inner.username})))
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
    drop(inner);
    if !is_known {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    Json(json!({"object": "list", "data": [{"id": format!("model-of-{id}")}]})).into_response()
}
