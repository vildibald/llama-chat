//! The web page, embedded into the binary. `make web` builds it.

use std::{
    hash::{DefaultHasher, Hash as _, Hasher as _},
    sync::Arc,
};

use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use rust_embed::{Embed, EmbeddedFile};

/// Everything the page loads comes from this server, except previews of pictures that the user is about
/// to send, and searches if the operator lets the browser make them.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' blob:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'; object-src 'none'";

/// The frame that draws documents. Nobody has checked them, and the libraries for them write their own
/// styles. So it is a page without an origin: it has no session, cannot read the page around it, and
/// cannot load or send anything but its own scripts.
const PREVIEW_SECURITY_POLICY: &str = "sandbox allow-scripts; default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src blob: data:; font-src blob: data:; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";

const INDEX: &str = "index.html";
const PREVIEW: &str = "preview.html";

/// Missing files do not fail the build, so the backend compiles without Node.
#[derive(Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Files;

/// `search` is the address that the page may ask, too.
pub fn routes(search: Option<&str>) -> Router {
    let search = search.map(|url| format!("; connect-src 'self' {url}"));
    let policy = format!("{CONTENT_SECURITY_POLICY}{}", search.unwrap_or_default());
    Router::new()
        .route("/", get(page))
        .route("/{*path}", get(page))
        .with_state(Arc::from(policy))
}

/// A file of the web page. Other paths are routes inside the page, so they get the page itself.
async fn page(State(policy): State<Arc<str>>, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if let Some(found) = Files::get(path) {
        return file(path, found, &headers, &policy);
    }
    if !is_route(path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    Files::get(INDEX).map_or_else(
        || {
            let help = "The web page is not part of this build. Run `make web` and build again.\n";
            (StatusCode::SERVICE_UNAVAILABLE, help).into_response()
        },
        |index| file(INDEX, index, &headers, &policy),
    )
}

/// Whether a path without a file can be a route inside the page. A wrong API call or a missing file
/// must not look like a success.
fn is_route(path: &str) -> bool {
    let first = path.split('/').next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    !["api", "auth", "assets"].contains(&first) && (path == INDEX || !last.contains('.'))
}

fn file(path: &str, file: EmbeddedFile, headers: &HeaderMap, policy: &str) -> Response {
    let tag = file
        .metadata
        .sha256_hash()
        .iter()
        .fold(String::from("\""), |tag, byte| format!("{tag}{byte:02x}"))
        // A changed policy has to reach browsers that have the page already.
        + &format!("-{:x}\"", hash(policy));
    let is_known = headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|known| known.as_bytes() == tag.as_bytes());
    let caching = if path.starts_with("assets/") {
        // The name contains a hash of the content.
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let policy = if path == PREVIEW {
        PREVIEW_SECURITY_POLICY
    } else {
        policy
    };
    let headers = [
        (header::CONTENT_TYPE, content_type(path)),
        (header::CACHE_CONTROL, caching),
        (header::ETAG, &tag),
        (header::CONTENT_SECURITY_POLICY, policy),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        // The page without an origin loads scripts, too. Everybody can read these files.
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    ];
    if is_known {
        (StatusCode::NOT_MODIFIED, headers).into_response()
    } else {
        (headers, Body::from(file.data)).into_response()
    }
}

fn hash(text: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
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
        tokio::spawn(async { axum::serve(listener, routes(None)).await });
        url
    }

    /// The script of the page itself. There are others, for workers and for previews.
    fn script() -> String {
        let help = "the web page is not built, run `make web`";
        let index = Files::get(INDEX).expect(help);
        let index = std::str::from_utf8(&index.data).unwrap();
        Files::iter()
            .find(|path| path.ends_with(".js") && index.contains(&format!("src=\"/{path}\"")))
            .expect(help)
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
    async fn the_page_can_ask_only_the_search() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let routes = routes(Some("https://search.example"));
        tokio::spawn(async { axum::serve(listener, routes).await });
        let of = async |path: &str| {
            let page = reqwest::get(format!("{server}/{path}")).await.unwrap();
            let header = |name: &str| page.headers()[name].to_str().unwrap().to_owned();
            (header("content-security-policy"), header("etag"))
        };
        let (policy, tag) = of("").await;
        let expected = "; connect-src 'self' https://search.example";
        assert_eq!(policy, format!("{CONTENT_SECURITY_POLICY}{expected}"));
        assert!(!of("preview.html").await.0.contains("connect-src"));
        let before = reqwest::get(format!("{}/", start().await)).await.unwrap();
        assert_ne!(before.headers()["etag"], tag);
    }

    #[tokio::test]
    async fn previews_are_shut_off() {
        script();
        let server = start().await;
        let page = reqwest::get(format!("{server}/preview.html"))
            .await
            .unwrap();
        assert_eq!(page.status(), 200);
        let policy = page.headers()["content-security-policy"].to_str().unwrap();
        let rules: Vec<_> = policy.split("; ").collect();
        for rule in ["sandbox allow-scripts", "default-src 'none'"] {
            assert!(rules.contains(&rule), "{policy}");
        }
        // With these, the page would get back what the sandbox takes from it.
        for rule in ["allow-same-origin", "connect-src", "unsafe-eval"] {
            assert!(!policy.contains(rule), "{policy}");
        }
        assert_eq!(page.headers()["access-control-allow-origin"], "*");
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
