//! `GET /api/files/{id}`: pictures of the user, and what tools and models have made besides text.
//! Nobody has checked it, so it must not run as a page of this server.

use std::{fmt::Write as _, ops::Range, sync::Arc};

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::get,
};

use crate::{
    auth::{self, Failure, Session},
    state::App,
    tools::File,
};

/// Browsers only draw or play them. SVG can contain scripts.
const SHOWN: [&str; 6] = [
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "video/mp4",
    "video/webm",
];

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
    request: HeaderMap,
) -> Result<Response, Failure> {
    let file = app.db.file(user.id, &id).await?.ok_or(Failure::NotFound)?;
    Ok(respond(file, &request))
}

/// The content of a file, or the part of it that the request asks for.
pub fn respond(file: File, request: &HeaderMap) -> Response {
    let is_shown = SHOWN.contains(&file.mime.as_str());
    let (mime, use_as) = if is_shown {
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
        (header::ACCEPT_RANGES, "bytes"),
    ];
    let size = file.content.len();
    let wanted = request.get(header::RANGE);
    match wanted.and_then(|range| range_of(range, size)) {
        None => (headers, file.content).into_response(),
        Some(Ok(range)) => {
            let content_range = format!("bytes {}-{}/{size}", range.start, range.end - 1);
            let content = Bytes::from(file.content).slice(range);
            let status = StatusCode::PARTIAL_CONTENT;
            let more = [(header::CONTENT_RANGE, content_range)];
            (status, headers, more, content).into_response()
        }
        Some(Err(Unsatisfiable)) => {
            let more = [(header::CONTENT_RANGE, format!("bytes */{size}"))];
            (StatusCode::RANGE_NOT_SATISFIABLE, more).into_response()
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Unsatisfiable;

/// The part of a file that a player asks for. Safari plays nothing without this. None for what
/// may be ignored, such as several parts.
fn range_of(header: &HeaderValue, size: usize) -> Option<Result<Range<usize>, Unsatisfiable>> {
    let (first, last) = header
        .to_str()
        .ok()?
        .strip_prefix("bytes=")?
        .split_once('-')?;
    let range = if first.is_empty() {
        // The last bytes.
        size.saturating_sub(last.parse().ok()?)..size
    } else {
        let first: usize = first.parse().ok()?;
        let last = if last.is_empty() {
            size
        } else {
            let last: usize = last.parse().ok()?;
            if last < first {
                return None;
            }
            last.saturating_add(1).min(size)
        };
        first..last
    };
    Some(if range.is_empty() {
        Err(Unsatisfiable)
    } else {
        Ok(range)
    })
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
    use super::*;

    #[test]
    fn reads_ranges() {
        for (range, expected) in [
            ("bytes=0-", Some(Ok(0..10))),
            ("bytes=2-4", Some(Ok(2..5))),
            ("bytes=2-99", Some(Ok(2..10))),
            ("bytes=-3", Some(Ok(7..10))),
            ("bytes=-99", Some(Ok(0..10))),
            ("bytes=10-", Some(Err(Unsatisfiable))),
            ("bytes=-0", Some(Err(Unsatisfiable))),
            ("bytes=4-2", None),
            ("bytes=0-1,4-5", None),
            ("bytes=-", None),
            ("lines=1-2", None),
        ] {
            assert_eq!(range_of(&HeaderValue::from_static(range), 10), expected);
        }
    }

    #[test]
    fn names_fit_into_a_header() {
        assert_eq!(
            super::encode("Môj plán\r\n\".xlsx"),
            "M%C3%B4j%20pl%C3%A1n%0D%0A%22.xlsx"
        );
    }
}
