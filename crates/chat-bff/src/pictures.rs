//! `/api/pictures`: the pictures of the editor with their versions, see docs/editor.md.

mod generate;
mod naming;

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, Path, Query, State,
        rejection::{BytesRejection, JsonRejection, QueryRejection},
    },
    http::{HeaderMap, StatusCode},
    middleware,
    response::Response,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::{self, Failure, Session},
    conversations::check_title,
    db::{Deleted, Picture, Version},
    files, media,
    state::App,
};

/// As much as the pictures of a message can have.
const MAX_UPLOAD: usize = 20 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/pictures", get(list).post(add))
        .route("/api/pictures/generate", post(generate::generate))
        .route("/api/pictures/{id}", get(read).patch(rename).delete(delete))
        .route("/api/pictures/{id}/name", post(naming::name))
        .route("/api/pictures/{id}/versions", post(save))
        .route(
            "/api/pictures/{id}/versions/{version}",
            get(content).delete(delete_version),
        )
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Result<Json<Value>, Failure> {
    let items = app.db.pictures(user.id).await?;
    Ok(Json(json!({"items": items})))
}

/// The body is the picture, and the name is in the address.
async fn add(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    name: Result<Query<Name>, QueryRejection>,
    body: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<Picture>), Failure> {
    let Query(Name { name }) = name.map_err(|_| Failure::BadRequest)?;
    let name = check_title(&name)?;
    let content = check(&app, user.id, body).await?;
    let picture = app.db.add_picture(user.id, name, &content).await?;
    Ok((StatusCode::CREATED, Json(picture)))
}

async fn read(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<Json<Value>, Failure> {
    let picture = app.db.picture(user.id, &id).await?;
    let picture = picture.ok_or(Failure::NotFound)?;
    let versions = app.db.versions(user.id, &id).await?;
    Ok(Json(json!({
        "id": picture.id,
        "name": picture.name,
        "updated_at": picture.updated_at,
        "versions": versions,
    })))
}

async fn rename(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
    body: Result<Json<Name>, JsonRejection>,
) -> Result<Json<Picture>, Failure> {
    let Json(Name { name }) = body.map_err(|_| Failure::BadRequest)?;
    let name = check_title(&name)?;
    let renamed = app.db.rename_picture(user.id, &id, name).await?;
    renamed.map(Json).ok_or(Failure::NotFound)
}

async fn delete(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<StatusCode, Failure> {
    if !app.db.delete_picture(user.id, &id).await? {
        return Err(Failure::NotFound);
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn save(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
    body: Result<Bytes, BytesRejection>,
) -> Result<(StatusCode, Json<Version>), Failure> {
    let content = check(&app, user.id, body).await?;
    let version = app.db.add_version(user.id, &id, &content).await?;
    let version = version.ok_or(Failure::NotFound)?;
    Ok((StatusCode::CREATED, Json(version)))
}

async fn content(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path((id, version)): Path<(String, i64)>,
    request: HeaderMap,
) -> Result<Response, Failure> {
    let picture = app.db.picture(user.id, &id).await?;
    let picture = picture.ok_or(Failure::NotFound)?;
    let content = app.db.version(user.id, &id, version).await?;
    let file = content.and_then(|content| media::picture(&picture.name, content));
    Ok(files::respond(file.ok_or(Failure::NotFound)?, &request))
}

async fn delete_version(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path((id, version)): Path<(String, i64)>,
) -> Result<StatusCode, Failure> {
    match app.db.delete_version(user.id, &id, version).await? {
        Deleted::Yes => Ok(StatusCode::NO_CONTENT),
        Deleted::IsFirst => Err(Failure::BadRequest),
        Deleted::NotFound => Err(Failure::NotFound),
    }
}

/// The content of an upload, if it is a picture and there is room for it.
async fn check(
    app: &App,
    user: i64,
    body: Result<Bytes, BytesRejection>,
) -> Result<Vec<u8>, Failure> {
    let content = body.map_err(|error| {
        if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
            Failure::TooLarge
        } else {
            Failure::BadRequest
        }
    })?;
    let file = media::picture("", content.into()).ok_or(Failure::NotAPicture)?;
    if app.is_storage_full(user).await? {
        return Err(Failure::StorageFull);
    }
    Ok(file.content)
}

#[cfg(test)]
mod tests;
