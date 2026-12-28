use reqwest::{Client, Method};

use super::*;
use crate::{
    config::Config,
    db::now_ms,
    testing::{self, TestApp},
};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfirst";
const JPEG: &[u8] = b"\xff\xd8\xffsecond";

struct Setup {
    _app: TestApp,
    url: String,
    http: Client,
}

impl Setup {
    /// With the users ana and ben, whose names are also their sessions.
    async fn new(edit: impl FnOnce(&mut Config)) -> Self {
        let app = testing::app(edit).await;
        for (id, name) in [(1, "ana"), (2, "ben")] {
            let db = &app.app.db;
            let user = db.ensure_user(id, name).await.unwrap();
            db.add_session(name, user, now_ms() + 60_000).await.unwrap();
        }
        let url = testing::start(&app).await;
        Self {
            _app: app,
            url,
            http: Client::new(),
        }
    }

    async fn send(
        &self,
        who: &str,
        method: Method,
        path: &str,
        body: impl Into<reqwest::Body>,
    ) -> reqwest::Response {
        let url = format!("{}/api/pictures{path}", self.url);
        let request = self.http.request(method, url).body(body);
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("content-type", "application/json")
            .header("x-requested-with", "llama-chat");
        request.send().await.unwrap()
    }

    async fn ask(
        &self,
        who: &str,
        method: Method,
        path: &str,
        body: impl Into<reqwest::Body>,
    ) -> (u16, Value) {
        let response = self.send(who, method, path, body).await;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or_default())
    }

    async fn get(&self, who: &str, path: &str) -> (u16, Value) {
        self.ask(who, Method::GET, path, "").await
    }

    /// Adds a picture of ana, and returns its path.
    async fn add(&self, name: &str) -> String {
        let path = format!("?name={name}");
        let (status, added) = self.ask("ana", Method::POST, &path, PNG).await;
        assert_eq!(status, 201, "{added}");
        format!("/{}", added["id"].as_str().unwrap())
    }

    /// The paths of its versions, the oldest first.
    async fn versions(&self, picture: &str) -> Vec<String> {
        let (status, read) = self.get("ana", picture).await;
        assert_eq!(status, 200);
        let versions = read["versions"].as_array().unwrap().iter();
        versions
            .map(|version| format!("{picture}/versions/{}", version["id"]))
            .collect()
    }

    async fn names(&self, who: &str) -> Vec<String> {
        let (_, list) = self.get(who, "").await;
        let items = list["items"].as_array().unwrap().iter();
        items
            .map(|item| item["name"].as_str().unwrap().to_owned())
            .collect()
    }
}

#[tokio::test]
async fn a_picture_from_the_beginning_to_the_end() {
    let setup = Setup::new(|_| {}).await;
    let fox = setup.add("%20Red%20fox%20").await;
    let cat = setup.add("cat").await;
    assert_eq!(setup.names("ana").await, ["cat", "Red fox"]);

    let path = format!("{fox}/versions");
    let (status, saved) = setup.ask("ana", Method::POST, &path, JPEG).await;
    assert_eq!((status, &saved["size"]), (201, &json!(JPEG.len())));
    assert_eq!(setup.names("ana").await, ["Red fox", "cat"]);
    let versions = setup.versions(&fox).await;
    assert_eq!(versions.len(), 2);
    for (path, mime, name, content) in [
        (&versions[0], "image/png", "Red%20fox.png", PNG),
        (&versions[1], "image/jpeg", "Red%20fox.jpg", JPEG),
    ] {
        let response = setup.send("ana", Method::GET, path, "").await;
        assert_eq!(response.status(), 200);
        let headers = response.headers();
        assert_eq!(headers["content-type"], mime);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let policy = headers["content-security-policy"].to_str().unwrap();
        assert!(policy.contains("sandbox"));
        let disposition = headers["content-disposition"].to_str().unwrap();
        assert!(disposition.ends_with(name), "{disposition}");
        assert_eq!(response.bytes().await.unwrap(), content);
    }

    let body = r#"{"name": "Blue fox"}"#;
    let (status, renamed) = setup.ask("ana", Method::PATCH, &fox, body).await;
    assert_eq!((status, &renamed["name"]), (200, &json!("Blue fox")));

    // The original stays.
    assert_eq!(
        setup.ask("ana", Method::DELETE, &versions[0], "").await.0,
        400
    );
    assert_eq!(
        setup.ask("ana", Method::DELETE, &versions[1], "").await.0,
        204
    );
    assert_eq!(setup.get("ana", &versions[1]).await.0, 404);
    assert_eq!(setup.versions(&fox).await, versions[..1]);

    assert_eq!(setup.ask("ana", Method::DELETE, &fox, "").await.0, 204);
    for path in [&fox, &versions[0]] {
        assert_eq!(setup.get("ana", path).await.0, 404);
        assert_eq!(setup.ask("ana", Method::DELETE, path, "").await.0, 404);
    }
    assert_eq!(setup.versions(&cat).await.len(), 1);
}

#[tokio::test]
async fn nobody_reaches_the_pictures_of_someone_else() {
    let setup = Setup::new(|_| {}).await;
    let fox = setup.add("fox").await;
    let version = setup.versions(&fox).await.remove(0);
    let other = setup.add("cat").await;
    let foreign = version.replace(&fox, &other);
    for (who, method, path, body) in [
        ("ben", Method::GET, &fox, ""),
        ("ben", Method::PATCH, &fox, r#"{"name": "mine"}"#),
        ("ben", Method::DELETE, &fox, ""),
        ("ben", Method::POST, &format!("{fox}/versions"), "\u{0}"),
        ("ben", Method::GET, &version, ""),
        ("ben", Method::DELETE, &version, ""),
        // A version of another picture.
        ("ana", Method::GET, &foreign, ""),
        ("ana", Method::DELETE, &foreign, ""),
    ] {
        let body = if body == "\u{0}" {
            PNG
        } else {
            body.as_bytes()
        };
        let (status, answer) = setup.ask(who, method, path, body).await;
        assert_eq!(status, 404, "{path}: {answer}");
    }
    assert_eq!(setup.names("ben").await, [""; 0]);
    assert_eq!(setup.versions(&fox).await, [version]);
    assert_eq!(setup.get("nobody", &fox).await.0, 401);
}

#[tokio::test]
async fn refuses_what_is_not_a_picture_or_has_no_name() {
    let setup = Setup::new(|_| {}).await;
    let fox = setup.add("fox").await;
    let versions = format!("{fox}/versions");
    let large = [PNG, &vec![0; MAX_UPLOAD]].concat();
    for (path, body, expected) in [
        ("?name=a", b"<svg/>".to_vec(), "not-a-picture"),
        ("?name=a", large.clone(), "too-large"),
        ("?name=%20", PNG.to_vec(), "bad-request"),
        ("", PNG.to_vec(), "bad-request"),
        (&versions, b"GIF89a".to_vec(), "not-a-picture"),
        (&versions, large, "too-large"),
    ] {
        let (_, answer) = setup.ask("ana", Method::POST, path, body).await;
        assert_eq!(answer["error"], expected, "{path}");
    }
    let (status, _) = setup
        .ask("ana", Method::PATCH, &fox, r#"{"name": ""}"#)
        .await;
    assert_eq!(status, 400);
    assert_eq!(setup.names("ana").await, ["fox"]);
    assert_eq!(setup.versions(&fox).await.len(), 1);
}

#[tokio::test]
async fn pictures_count_towards_the_storage() {
    let setup = Setup::new(|config| config.limits.storage_mb_per_user = 1).await;
    let fox = setup.add("fox").await;
    let versions = format!("{fox}/versions");
    let large = [PNG, &vec![0; 1 << 20]].concat();
    let (status, _) = setup.ask("ana", Method::POST, &versions, large).await;
    assert_eq!(status, 201);
    for path in [versions.as_str(), "?name=cat"] {
        let (status, answer) = setup.ask("ana", Method::POST, path, PNG).await;
        assert_eq!((status, &answer["error"]), (507, &json!("storage-full")));
    }
    // Of others, they do not count.
    let (status, _) = setup.ask("ben", Method::POST, "?name=cat", PNG).await;
    assert_eq!(status, 201);
    let last = setup.versions(&fox).await.pop().unwrap();
    setup.ask("ana", Method::DELETE, &last, "").await;
    setup.add("cat").await;
}
