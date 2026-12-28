//! `GET /api/files/{id}`: what tools have returned besides text. Nobody has checked it, so it must
//! not run as a page of this server.

use std::{fmt::Write as _, sync::Arc};

use axum::{
    Extension, Router,
    extract::{Path, State},
    http::header,
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};

use crate::{
    auth::{self, Failure, Session},
    state::App,
};

/// Browsers only draw them. SVG can contain scripts.
const PICTURES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/files/{id}", get(read))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn read(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<Response, Failure> {
    let file = app.db.file(user.id, &id).await?.ok_or(Failure::NotFound)?;
    let is_picture = PICTURES.contains(&file.mime.as_str());
    let (mime, use_as) = if is_picture {
        (file.mime.as_str(), "inline")
    } else {
        ("application/octet-stream", "attachment")
    };
    let disposition = format!("{use_as}; filename*=UTF-8''{}", encode(&file.name));
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CONTENT_DISPOSITION, &disposition),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        ),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((headers, file.content).into_response())
}

fn encode(name: &str) -> String {
    name.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-._".contains(&byte) {
            out.push(byte.into());
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_fit_into_a_header() {
        assert_eq!(
            super::encode("Môj plán\r\n\".xlsx"),
            "M%C3%B4j%20pl%C3%A1n%0D%0A%22.xlsx"
        );
    }
}
