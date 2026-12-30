//! `POST /api/pictures/{id}/name`: a chat model finds a name for a new picture.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State, rejection::JsonRejection},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;

use crate::{
    auth::{Failure, Session},
    chat::names::{self, Content},
    db::Picture,
    media,
    state::App,
};

#[derive(Deserialize)]
pub struct Naming {
    /// A chat model.
    model: String,
    #[serde(flatten)]
    from: From,
}

/// What the name is made from.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum From {
    /// What the user has asked for.
    Description(String),
    /// A small copy of the picture in base64, for a model that can see.
    Preview(String),
}

/// A name that the user gives in the meantime stays.
pub async fn name(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
    body: Result<Json<Naming>, JsonRejection>,
) -> Result<Json<Picture>, Failure> {
    let Json(Naming { model, from }) = body.map_err(|_| Failure::BadRequest)?;
    let picture = app.db.picture(user.id, &id).await?;
    let picture = picture.ok_or(Failure::NotFound)?;
    let preview;
    let content = match &from {
        From::Description(text) if text.trim().is_empty() => return Err(Failure::BadRequest),
        From::Description(text) => Content::Description(text),
        From::Preview(content) => {
            let content = STANDARD.decode(content).map_err(|_| Failure::BadRequest)?;
            preview = media::picture("", content).ok_or(Failure::NotAPicture)?;
            Content::Picture(&preview)
        }
    };
    if let Some(name) = names::find(&app, &user, &model, &id, &content).await? {
        let before = &picture.name;
        app.db.replace_name(user.id, &id, before, &name).await?;
    }
    let picture = app.db.picture(user.id, &id).await?;
    picture.map(Json).ok_or(Failure::NotFound)
}
