//! `/api/announcements` and `/api/admin/announcements`: what admins tell all users, see
//! docs/announcements.md.

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    middleware,
    routing::{get, post, put},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    auth::{self, Failure, Session},
    db::{Announcement, Draft},
    state::App,
};

const MAX_CHARS: usize = 2000;

type Body<T> = Result<Json<T>, JsonRejection>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seen {
    updated_at: i64,
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    let admin = Router::new()
        .route("/api/admin/announcements", get(list).post(add))
        .route("/api/admin/announcements/{id}", put(change).delete(delete))
        .route_layer(middleware::from_fn(auth::require_admin));
    Router::new()
        .route("/api/announcements", get(visible))
        .route("/api/announcements/{id}/close", post(close))
        .merge(admin)
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn visible(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Result<Json<Value>, Failure> {
    let items = app.db.open_announcements(user.id).await?;
    Ok(Json(json!({"items": items})))
}

/// One that is gone or was changed is no error: the page learns about it soon.
async fn close(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<i64>,
    body: Body<Seen>,
) -> Result<StatusCode, Failure> {
    let Json(seen) = body.map_err(|_| Failure::BadRequest)?;
    let db = &app.db;
    db.close_announcement(user.id, id, seen.updated_at).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(State(app): State<Arc<App>>) -> Result<Json<Value>, Failure> {
    let items = app.db.announcements().await?;
    Ok(Json(json!({"items": items})))
}

async fn add(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    body: Body<Draft>,
) -> Result<(StatusCode, Json<Announcement>), Failure> {
    let added = app.db.add_announcement(&check(body)?).await?;
    tracing::info!(username = user.username, id = added.id, "new announcement");
    Ok((StatusCode::CREATED, Json(added)))
}

async fn change(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<i64>,
    body: Body<Draft>,
) -> Result<Json<Announcement>, Failure> {
    let changed = app.db.change_announcement(id, &check(body)?).await?;
    let changed = changed.ok_or(Failure::NotFound)?;
    tracing::info!(username = user.username, id, "announcement changed");
    Ok(Json(changed))
}

async fn delete(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<i64>,
) -> Result<StatusCode, Failure> {
    if !app.db.delete_announcement(id).await? {
        return Err(Failure::NotFound);
    }
    tracing::info!(username = user.username, id, "announcement deleted");
    Ok(StatusCode::NO_CONTENT)
}

fn check(body: Body<Draft>) -> Result<Draft, Failure> {
    let Json(mut draft) = body.map_err(|_| Failure::BadRequest)?;
    draft.text = draft.text.trim().into();
    let has_text = !draft.text.is_empty() && draft.text.chars().count() <= MAX_CHARS;
    // Without a start or an end, any time is right.
    let is_order_right = draft
        .starts_at
        .zip(draft.ends_at)
        .is_none_or(|(start, end)| start < end);
    (has_text && is_order_right)
        .then_some(draft)
        .ok_or(Failure::BadRequest)
}

#[cfg(test)]
mod tests {
    use reqwest::{Client, Method};

    use super::*;
    use crate::{
        db::now_ms,
        testing::{self, TestApp},
    };

    const ALL: &str = "/api/admin/announcements";

    struct Setup {
        _app: TestApp,
        url: String,
        http: Client,
    }

    impl Setup {
        /// With the admin ana and the users ben and eva, whose names are also their sessions.
        async fn new() -> Self {
            let app = testing::app(|_| {}).await;
            for (id, name) in [(1, "ana"), (2, "ben"), (3, "eva")] {
                let db = &app.app.db;
                let user = db.ensure_user(id, name).await.unwrap();
                db.set_admin(user, name == "ana").await.unwrap();
                db.add_session(name, user, now_ms() + 60_000).await.unwrap();
            }
            let url = testing::start(&app).await;
            let http = Client::new();
            Self {
                _app: app,
                url,
                http,
            }
        }

        async fn ask(&self, who: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
            let request = self.http.request(method, format!("{}{path}", self.url));
            let request = request
                .header("cookie", format!("llama_chat_session={who}"))
                .header("x-requested-with", "llama-chat")
                .json(&body);
            let response = request.send().await.unwrap();
            let status = response.status().as_u16();
            let text = response.text().await.unwrap();
            (status, serde_json::from_str(&text).unwrap_or_default())
        }

        async fn add(&self, body: Value) -> Value {
            let (status, added) = self.ask("ana", Method::POST, ALL, body).await;
            assert_eq!(status, 201, "{added}");
            added
        }

        /// The texts that a user sees.
        async fn seen(&self, who: &str) -> Vec<String> {
            let path = "/api/announcements";
            let (status, list) = self.ask(who, Method::GET, path, Value::Null).await;
            assert_eq!(status, 200);
            let items = list["items"].as_array().unwrap().iter();
            items
                .map(|item| item["text"].as_str().unwrap().to_owned())
                .collect()
        }

        /// Closes the version that `seen` is.
        async fn close(&self, who: &str, seen: &Value) {
            let path = format!("/api/announcements/{}/close", seen["id"]);
            let body = json!({"updated_at": seen["updated_at"]});
            assert_eq!(self.ask(who, Method::POST, &path, body).await.0, 204);
        }
    }

    #[tokio::test]
    async fn an_announcement_from_the_beginning_to_the_end() {
        let setup = Setup::new().await;
        let added = setup.add(json!({"text": " Hi ", "kind": "info"})).await;
        assert_eq!(added["text"], "Hi");
        setup.add(json!({"text": "Two", "kind": "warning"})).await;
        for who in ["ana", "ben"] {
            assert_eq!(setup.seen(who).await, ["Two", "Hi"]);
        }

        let one = format!("{ALL}/{}", added["id"]);
        let body = json!({"text": "Hello", "kind": "warning", "ends_at": now_ms() + 60_000});
        let (status, changed) = setup.ask("ana", Method::PUT, &one, body.clone()).await;
        assert_eq!((status, &changed["kind"]), (200, &json!("warning")));
        assert_eq!(changed["ends_at"], body["ends_at"]);
        assert_eq!(setup.seen("ben").await, ["Two", "Hello"]);

        let deleted = setup.ask("ana", Method::DELETE, &one, Value::Null).await;
        assert_eq!(deleted.0, 204);
        assert_eq!(setup.seen("ben").await, ["Two"]);
        for (method, body) in [(Method::PUT, body), (Method::DELETE, Value::Null)] {
            let answer = setup.ask("ana", method, &one, body).await;
            assert_eq!(answer, (404, json!({"error": "not-found"})));
        }
    }

    #[tokio::test]
    async fn only_admins_write_and_see_all() {
        let setup = Setup::new().await;
        let added = setup.add(json!({"text": "Hi", "kind": "info"})).await;
        let one = format!("{ALL}/{}", added["id"]);
        let body = json!({"text": "Mine", "kind": "info"});
        for (method, path) in [
            (Method::GET, ALL),
            (Method::POST, ALL),
            (Method::PUT, &one),
            (Method::DELETE, &one),
        ] {
            let answer = setup.ask("ben", method.clone(), path, body.clone()).await;
            let expected = (403, json!({"error": "not-admin"}));
            assert_eq!(answer, expected, "{method} {path}");
            let answer = setup
                .ask("nobody", method.clone(), path, body.clone())
                .await;
            assert_eq!(answer.0, 401, "{method} {path}");
        }
        assert_eq!(setup.seen("ben").await, ["Hi"]);
    }

    #[tokio::test]
    async fn is_visible_from_the_start_to_the_end() {
        let setup = Setup::new().await;
        let (past, future) = (now_ms() - 60_000, now_ms() + 60_000);
        for (text, starts_at, ends_at) in [
            ("planned", Some(future), None),
            ("over", None, Some(past)),
            ("running", Some(past), Some(future)),
            ("begun", Some(past), None),
            ("ending", None, Some(future)),
        ] {
            let body =
                json!({"text": text, "kind": "info", "starts_at": starts_at, "ends_at": ends_at});
            setup.add(body).await;
        }
        assert_eq!(setup.seen("ben").await, ["ending", "begun", "running"]);
        let (_, all) = setup.ask("ana", Method::GET, ALL, Value::Null).await;
        assert_eq!(all["items"].as_array().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn stays_closed_for_one_user_until_it_changes() {
        let setup = Setup::new().await;
        let first = setup.add(json!({"text": "One", "kind": "info"})).await;
        setup.close("ben", &first).await;
        setup.close("ben", &first).await;
        assert_eq!(setup.seen("ben").await, Vec::<String>::new());
        assert_eq!(setup.seen("eva").await, ["One"]);

        let one = format!("{ALL}/{}", first["id"]);
        let body = json!({"text": "Two", "kind": "info"});
        let (_, second) = setup.ask("ana", Method::PUT, &one, body).await;
        assert_eq!(setup.seen("ben").await, ["Two"]);
        // Eva still has the old text on the screen, and has not read the new one.
        setup.close("eva", &first).await;
        assert_eq!(setup.seen("eva").await, ["Two"]);
        setup.close("eva", &second).await;
        assert_eq!(setup.seen("eva").await, Vec::<String>::new());

        setup.ask("ana", Method::DELETE, &one, Value::Null).await;
        setup.close("ben", &second).await;
    }

    #[tokio::test]
    async fn refuses_wrong_input() {
        let setup = Setup::new().await;
        let longest = "\u{1f999}".repeat(MAX_CHARS);
        setup.add(json!({"text": longest, "kind": "info"})).await;
        for body in [
            json!({"text": " ", "kind": "info"}),
            json!({"text": format!("{longest}x"), "kind": "info"}),
            json!({"text": "Hi", "kind": "loud"}),
            json!({"text": "Hi"}),
            json!({"text": "Hi", "kind": "info", "starts_at": 5, "ends_at": 5}),
            json!({"text": "Hi", "kind": "info", "typo": 1}),
        ] {
            let answer = setup.ask("ana", Method::POST, ALL, body.clone()).await;
            assert_eq!(answer, (400, json!({"error": "bad-request"})), "{body}");
        }
        assert_eq!(setup.seen("ben").await.len(), 1);
    }
}
