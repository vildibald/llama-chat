//! `/api/conversations`: the chats of a user, see docs/conversations.md.

use std::sync::Arc;

use axum::{
    Extension, Json, Router,
    extract::{Path, Query, State, rejection::JsonRejection},
    http::StatusCode,
    middleware,
    routing::get,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    auth::{self, Failure, Session},
    db::{self, Conversation, Cursor, Models},
    state::App,
};

const PAGE: u32 = 50;
const MAX_TITLE_CHARS: usize = 200;
const MAX_TOOLS_OFF: usize = 1000;
const MAX_SKILLS: usize = 20;
/// Of the name of a tool, a skill or an effort.
const MAX_NAME_BYTES: usize = 64;

type Body<T> = Result<Json<T>, JsonRejection>;

#[derive(Deserialize)]
struct ListQuery {
    after: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct New {
    model: String,
    #[serde(default)]
    effort: String,
    #[serde(default)]
    image_model: String,
    #[serde(default)]
    video_model: String,
    title: Option<String>,
    #[serde(default)]
    tools_off: Vec<String>,
    #[serde(default)]
    skills: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    model: Option<String>,
    /// Empty: the default of the model.
    effort: Option<String>,
    /// Empty: the chat model chooses.
    image_model: Option<String>,
    video_model: Option<String>,
    title: Option<String>,
    tools_off: Option<Vec<String>>,
    skills: Option<Vec<String>>,
}

#[derive(Serialize)]
struct WithItems {
    #[serde(flatten)]
    conversation: Conversation,
    items: Vec<Value>,
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/conversations", get(list).post(create))
        .route(
            "/api/conversations/{id}",
            get(read).patch(change).delete(delete),
        )
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

/// One page, the most recently active first. `next` leads to the page after it.
async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>, Failure> {
    let after = query.after.as_deref().map(parse_cursor).transpose()?;
    // One more than fits on the page tells whether there are more.
    let found = app.db.conversations(user.id, after.as_ref(), PAGE + 1);
    let mut items = found.await?;
    let has_more = items.len() > PAGE as usize;
    items.truncate(PAGE as usize);
    let last = items.last().filter(|_| has_more);
    let next = last.map(|last| format!("{}.{}", last.updated_at, last.id));
    Ok(Json(json!({"items": items, "next": next})))
}

fn parse_cursor(text: &str) -> Result<Cursor, Failure> {
    let (updated_at, id) = text.split_once('.').ok_or(Failure::BadRequest)?;
    Ok(Cursor {
        updated_at: updated_at.parse().map_err(|_| Failure::BadRequest)?,
        id: id.to_owned(),
    })
}

async fn create(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    body: Body<New>,
) -> Result<(StatusCode, Json<Conversation>), Failure> {
    let Json(new) = body.map_err(|_| Failure::BadRequest)?;
    let title = new.title.as_deref().map(check_title).transpose()?;
    let models = Models {
        chat: check_model(&new.model)?,
        effort: check_effort(&new.effort)?,
        image: &new.image_model,
        video: &new.video_model,
    };
    let off = check_names(new.tools_off, MAX_TOOLS_OFF)?;
    let skills = check_names(new.skills, MAX_SKILLS)?;
    let title = title.unwrap_or_default();
    let created = app
        .db
        .add_conversation(user.id, title, models, &off, &skills);
    let created = created.await?;
    Ok((StatusCode::CREATED, Json(created)))
}

async fn read(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<Json<WithItems>, Failure> {
    let conversation = app.db.conversation(user.id, &id).await?;
    let conversation = conversation.ok_or(Failure::NotFound)?;
    let items = app.db.items(user.id, &id).await?;
    Ok(Json(WithItems {
        conversation,
        items,
    }))
}

async fn change(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
    body: Body<Change>,
) -> Result<Json<Conversation>, Failure> {
    let Json(change) = body.map_err(|_| Failure::BadRequest)?;
    let title = change.title.as_deref().map(check_title).transpose()?;
    let model = change.model.as_deref().map(check_model).transpose()?;
    let effort = change.effort.as_deref().map(check_effort).transpose()?;
    let off = change
        .tools_off
        .map(|names| check_names(names, MAX_TOOLS_OFF));
    let off = off.transpose()?;
    let skills = change.skills.map(|names| check_names(names, MAX_SKILLS));
    let skills = skills.transpose()?;
    let change = db::Change {
        title,
        model,
        effort,
        image_model: change.image_model.as_deref(),
        video_model: change.video_model.as_deref(),
        tools_off: off.as_deref(),
        skills: skills.as_deref(),
    };
    let changed = app.db.change_conversation(user.id, &id, change);
    changed.await?.map(Json).ok_or(Failure::NotFound)
}

async fn delete(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
) -> Result<StatusCode, Failure> {
    if app.db.delete_conversation(user.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure::NotFound)
    }
}

pub fn check_title(title: &str) -> Result<&str, Failure> {
    let title = title.trim();
    let is_valid = !title.is_empty() && title.chars().count() <= MAX_TITLE_CHARS;
    is_valid.then_some(title).ok_or(Failure::BadRequest)
}

/// Whether the model exists is for llama-lb to say when a message is sent.
fn check_model(model: &str) -> Result<&str, Failure> {
    (!model.is_empty())
        .then_some(model)
        .ok_or(Failure::BadRequest)
}

/// Which ones the model has can change, so that is looked up when a message is sent.
fn check_effort(effort: &str) -> Result<&str, Failure> {
    (effort.len() <= MAX_NAME_BYTES)
        .then_some(effort)
        .ok_or(Failure::BadRequest)
}

/// The names may be unknown, because a server can be away for a while, and skills come and go.
fn check_names(mut names: Vec<String>, max: usize) -> Result<Vec<String>, Failure> {
    names.sort();
    names.dedup();
    let is_name = |name: &String| (1..=MAX_NAME_BYTES).contains(&name.len());
    let is_valid = names.len() <= max && names.iter().all(is_name);
    is_valid.then_some(names).ok_or(Failure::BadRequest)
}

#[cfg(test)]
mod tests {
    use reqwest::{Client, Method};

    use super::*;
    use crate::{
        db::now_ms,
        testing::{self, TestApp},
    };

    struct Setup {
        app: TestApp,
        url: String,
        http: Client,
    }

    impl Setup {
        /// With the users ana and ben, whose names are also their sessions.
        async fn new() -> Self {
            let app = testing::app(|_| {}).await;
            for (id, name) in [(1, "ana"), (2, "ben")] {
                let db = &app.app.db;
                let user = db.ensure_user(id, name).await.unwrap();
                db.add_session(name, user, now_ms() + 60_000).await.unwrap();
            }
            let url = testing::start(&app).await + "/api/conversations";
            let http = Client::new();
            Self { app, url, http }
        }

        /// The status and the body, null if there is none.
        async fn ask(&self, who: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
            let request = self.http.request(method, format!("{}{path}", self.url));
            let request = request
                .header("cookie", format!("llama_chat_session={who}"))
                .header("x-requested-with", "llama-chat");
            let request = if body.is_null() {
                request
            } else {
                request.json(&body)
            };
            let response = request.send().await.unwrap();
            let status = response.status().as_u16();
            let text = response.text().await.unwrap();
            (status, serde_json::from_str(&text).unwrap_or_default())
        }

        async fn get(&self, who: &str, path: &str) -> (u16, Value) {
            self.ask(who, Method::GET, path, Value::Null).await
        }

        async fn create(&self, who: &str, body: Value) -> Value {
            let (status, chat) = self.ask(who, Method::POST, "", body).await;
            assert_eq!(status, 201, "{chat}");
            chat
        }
    }

    #[tokio::test]
    async fn a_conversation_from_the_beginning_to_the_end() {
        let setup = Setup::new().await;
        let chat = setup.create("ana", json!({"model": "m1"})).await;
        assert_eq!((&chat["title"], &chat["model"]), (&json!(""), &json!("m1")));
        let path = format!("/{}", chat["id"].as_str().unwrap());

        let body = json!({"title": "  Travel plans "});
        let (status, renamed) = setup.ask("ana", Method::PATCH, &path, body).await;
        assert_eq!((status, &renamed["title"]), (200, &json!("Travel plans")));
        assert_eq!(renamed["model"], "m1");
        let body = json!({"model": "m2"});
        let (_, changed) = setup.ask("ana", Method::PATCH, &path, body).await;
        assert_eq!(changed["title"], "Travel plans");
        assert_eq!(changed["model"], "m2");
        assert_eq!(changed["updated_at"], chat["updated_at"]);

        for (key, other) in [
            ("image_model", "video_model"),
            ("video_model", "image_model"),
        ] {
            assert_eq!(chat[key], "");
            for name in ["painter", ""] {
                let body = json!({key: name});
                let (_, changed) = setup.ask("ana", Method::PATCH, &path, body).await;
                assert_eq!(changed[key], name);
                assert_eq!(changed[other], "");
                assert_eq!(changed["model"], "m2");
            }
        }

        assert_eq!(chat["tools_off"], json!([]));
        let body = json!({"tools_off": ["b__x", "a", "a"]});
        let (_, changed) = setup.ask("ana", Method::PATCH, &path, body).await;
        assert_eq!(changed["tools_off"], json!(["a", "b__x"]));
        let body = json!({"title": "Travel plans"});
        let (_, changed) = setup.ask("ana", Method::PATCH, &path, body).await;
        assert_eq!(changed["tools_off"], json!(["a", "b__x"]));
        for names in [json!([""]), json!(["x".repeat(65)]), json!("a")] {
            let body = json!({"tools_off": names});
            let (status, _) = setup.ask("ana", Method::PATCH, &path, body).await;
            assert_eq!(status, 400);
        }

        assert_eq!(chat["effort"], "");
        for effort in ["high", ""] {
            let body = json!({"effort": effort});
            let (_, changed) = setup.ask("ana", Method::PATCH, &path, body).await;
            assert_eq!(changed["effort"], effort);
        }
        let body = json!({"effort": "x".repeat(65)});
        let (status, _) = setup.ask("ana", Method::PATCH, &path, body).await;
        assert_eq!(status, 400);

        assert_eq!(chat["skills"], json!([]));
        let body = json!({"skills": ["xlsx", "gone", "xlsx"]});
        let (_, changed) = setup.ask("ana", Method::PATCH, &path, body).await;
        assert_eq!(changed["skills"], json!(["gone", "xlsx"]));
        assert_eq!(changed["tools_off"], json!(["a", "b__x"]));
        let many: Vec<_> = (0..21).map(|i| i.to_string()).collect();
        for names in [json!([""]), json!(many)] {
            let body = json!({"skills": names});
            let (status, _) = setup.ask("ana", Method::PATCH, &path, body).await;
            assert_eq!(status, 400);
        }
        let body = json!({"skills": []});
        let (status, _) = setup.ask("ben", Method::PATCH, &path, body).await;
        assert_eq!(status, 404);
        let new = setup
            .create(
                "ana",
                json!({"model": "m1", "effort": "low", "image_model": "painter", "video_model": "filmer",
                    "skills": ["docx"]}),
            )
            .await;
        assert_eq!(new["skills"], json!(["docx"]));
        assert_eq!(new["effort"], "low");
        assert_eq!(new["image_model"], "painter");
        assert_eq!(new["video_model"], "filmer");
        let new = format!("/{}", new["id"].as_str().unwrap());
        setup.ask("ana", Method::DELETE, &new, Value::Null).await;

        let item = json!({"type": "message", "role": "user", "content": "Hi \u{1f999}"});
        let db = &setup.app.app.db;
        let id = chat["id"].as_str().unwrap();
        assert!(
            db.append_items(1, id, std::slice::from_ref(&item))
                .await
                .unwrap()
        );
        let (status, read) = setup.get("ana", &path).await;
        assert_eq!((status, &read["items"]), (200, &json!([item])));
        assert_eq!(read["title"], "Travel plans");

        let deleted = setup.ask("ana", Method::DELETE, &path, Value::Null).await;
        assert_eq!(deleted.0, 204);
        assert_eq!(setup.get("ana", &path).await.0, 404);
        let (_, list) = setup.get("ana", "").await;
        assert_eq!(list, json!({"items": [], "next": null}));
    }

    #[tokio::test]
    async fn nobody_reaches_the_conversations_of_someone_else() {
        let setup = Setup::new().await;
        let chat = setup
            .create("ana", json!({"model": "m", "title": "Secret"}))
            .await;
        let theirs = format!("/{}", chat["id"].as_str().unwrap());
        for path in [theirs.as_str(), "/nope"] {
            for (method, body) in [
                (Method::GET, Value::Null),
                (Method::PATCH, json!({"title": "Mine"})),
                (Method::DELETE, Value::Null),
            ] {
                let answer = setup.ask("ben", method, path, body).await;
                assert_eq!(answer, (404, json!({"error": "not-found"})), "{path}");
            }
        }
        let (_, list) = setup.get("ben", "").await;
        assert_eq!(list["items"], json!([]));
        let (_, list) = setup.get("ana", "").await;
        assert_eq!(list["items"], json!([chat]));
    }

    #[tokio::test]
    async fn a_long_list_comes_in_pages() {
        let setup = Setup::new().await;
        for _ in 0..=PAGE {
            setup.create("ana", json!({"model": "m"})).await;
        }
        let (_, first) = setup.get("ana", "").await;
        assert_eq!(first["items"].as_array().unwrap().len(), PAGE as usize);
        let next = format!("?after={}", first["next"].as_str().unwrap());
        let (_, second) = setup.get("ana", &next).await;
        assert_eq!(second["items"].as_array().unwrap().len(), 1);
        assert_eq!(second["next"], Value::Null);
    }

    #[tokio::test]
    async fn wrong_requests_change_nothing() {
        let setup = Setup::new().await;
        let refused = (400, json!({"error": "bad-request"}));
        for body in [
            json!({}),
            json!({"model": ""}),
            json!({"model": "m", "title": " "}),
            json!({"model": "m", "title": "x".repeat(201)}),
            json!({"model": "m", "typo": 1}),
        ] {
            let answer = setup.ask("ana", Method::POST, "", body.clone()).await;
            assert_eq!(answer, refused, "{body}");
        }
        for after in ["junk", "x.y"] {
            let answer = setup.get("ana", &format!("?after={after}")).await;
            assert_eq!(answer, refused, "{after}");
        }
        let (_, list) = setup.get("ana", "").await;
        assert_eq!(list["items"], json!([]));
        let title = "\u{e4}".repeat(200);
        setup
            .create("ana", json!({"model": "m", "title": title}))
            .await;
    }

    #[tokio::test]
    async fn needs_a_session_and_the_header() {
        let setup = Setup::new().await;
        for path in ["", "/x"] {
            let answer = setup.get("nobody", path).await;
            assert_eq!(answer, (401, json!({"error": "not-logged-in"})), "{path}");
        }
        let request = setup.http.post(&setup.url).json(&json!({"model": "m"}));
        let request = request.header("cookie", "llama_chat_session=ana");
        assert_eq!(request.send().await.unwrap().status(), 403);
    }
}
