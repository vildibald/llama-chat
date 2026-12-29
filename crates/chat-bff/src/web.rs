//! The web page, embedded into the binary. `make web` builds it.

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rust_embed::{Embed, EmbeddedFile};

/// Everything the page loads comes from this server, except previews of pictures that the user is about
/// to send.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' blob:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; object-src 'none'";

const INDEX: &str = "index.html";

/// Missing files do not fail the build, so the backend compiles without Node.
#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Files;

pub fn routes() -> Router {
    Router::new()
        .route("/", get(page))
        .route("/{*path}", get(page))
}

/// A file of the web page. Other paths are routes inside the page, so they get the page itself.
async fn page(uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if let Some(found) = Files::get(path) {
        return file(path, found, &headers);
    }
    if !is_route(path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    Files::get(INDEX).map_or_else(
        || {
            let help = "The web page is not part of this build. Run `make web` and build again.\n";
            (StatusCode::SERVICE_UNAVAILABLE, help).into_response()
        },
        |index| file(INDEX, index, &headers),
    )
}

/// Whether a path without a file can be a route inside the page. A wrong API call or a missing file
/// must not look like a success.
fn is_route(path: &str) -> bool {
    let first = path.split('/').next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    !["api", "auth", "assets"].contains(&first) && (path == INDEX || !last.contains('.'))
}

fn file(path: &str, file: EmbeddedFile, headers: &HeaderMap) -> Response {
    let tag = file
        .metadata
        .sha256_hash()
        .iter()
        .fold(String::from("\""), |tag, byte| format!("{tag}{byte:02x}"))
        + "\"";
    let is_known = headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|known| known.as_bytes() == tag.as_bytes());
    let caching = if path.starts_with("assets/") {
        // The name contains a hash of the content.
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = [
        (header::CONTENT_TYPE, content_type(path)),
        (header::CACHE_CONTROL, caching),
        (header::ETAG, &tag),
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    if is_known {
        (StatusCode::NOT_MODIFIED, headers).into_response()
    } else {
        (headers, Body::from(file.data)).into_response()
    }
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, extension)| extension) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

/// These need the built page, see `make test`.
#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;

    use super::*;

    async fn start() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async { axum::serve(listener, routes()).await });
        url
    }

    /// The script of the page itself. The others are for workers.
    fn script() -> String {
        Files::iter()
            .find(|path| path.starts_with("assets/index-") && path.ends_with(".js"))
            .expect("the web page is not built, run `make web`")
            .into_owned()
    }

    #[tokio::test]
    async fn serves_the_page_and_its_script() {
        let (server, script) = (start().await, script());
        let page = reqwest::get(format!("{server}/")).await.unwrap();
        assert_eq!(page.status(), 200);
        let headers = page.headers();
        assert_eq!(headers["content-type"], "text/html; charset=utf-8");
        assert_eq!(headers["cache-control"], "no-cache");
        assert_eq!(headers["content-security-policy"], CONTENT_SECURITY_POLICY);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert!(page.text().await.unwrap().contains(&script));

        let script = reqwest::get(format!("{server}/{script}")).await.unwrap();
        let headers = script.headers();
        assert_eq!(headers["content-type"], "text/javascript; charset=utf-8");
        assert!(
            headers["cache-control"]
                .to_str()
                .unwrap()
                .contains("immutable")
        );
    }

    #[tokio::test]
    async fn only_routes_of_the_page_fall_back_to_it() {
        script();
        let server = start().await;
        for (path, status) in [
            ("/chat/42", 200),
            ("/apiary", 200),
            ("/api", 404),
            ("/api/nope", 404),
            ("/auth/nope", 404),
            ("/assets/nope", 404),
            ("/nope.js", 404),
            ("/%2e%2e/package.json", 404),
        ] {
            let response = reqwest::get(format!("{server}{path}")).await.unwrap();
            assert_eq!(response.status(), status, "{path}");
        }
        let post = reqwest::Client::new().post(format!("{server}/chat"));
        assert_eq!(post.send().await.unwrap().status(), 405);
    }

    #[tokio::test]
    async fn an_unchanged_file_is_not_sent_again() {
        script();
        let url = format!("{}/", start().await);
        let first = reqwest::get(&url).await.unwrap();
        let request = reqwest::Client::new()
            .get(&url)
            .header("if-none-match", &first.headers()["etag"]);
        assert_eq!(request.send().await.unwrap().status(), 304);
    }

    #[test]
    fn every_file_has_a_known_type() {
        for path in Files::iter() {
            assert_ne!(content_type(&path), content_type(""), "{path}");
        }
    }
}
