//! Searches that the open page of the user makes at Exa, which needs no key for a few of them. From the
//! server, all users together would soon be too many.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use anyhow::{Context as _, Result, bail};
use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::StatusCode,
    middleware,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc::Sender, oneshot},
    time::timeout,
};
use url::Url;

use crate::{
    auth::{self, Failure, Session},
    db::random_id,
    events::Event,
    state::App,
};

/// A little more than the page gives Exa.
const TIME: Duration = Duration::from_secs(20);
/// Unlike the usual one, it can leave out old pages, and answers in JSON.
const TOOL: &str = "web_search_advanced_exa";

/// The page that waits for the answer of the model.
pub struct OpenPage<'a> {
    pub user: i64,
    pub conversation: &'a str,
    pub events: &'a Sender<Event>,
}

/// What Exa has answered to the page. The status is 0 if it could not be reached.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    status: u16,
    text: String,
}

struct Waiting {
    user: i64,
    conversation: String,
    answer: oneshot::Sender<Answer>,
}

pub struct Browser {
    url: String,
    waiting: Mutex<HashMap<String, Waiting>>,
}

/// Forgets the question when nobody waits for its answer any more.
struct Asked<'a> {
    id: String,
    browser: &'a Browser,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        self.browser.waiting().remove(&self.id);
    }
}

impl Browser {
    pub fn new(url: &str) -> Self {
        Self {
            url: url.to_owned(),
            waiting: Mutex::default(),
        }
    }

    /// The site that the page has to be allowed to ask.
    pub fn origin(&self) -> Option<String> {
        let url = Url::parse(&self.url).ok()?;
        Some(url.origin().ascii_serialization())
    }

    fn waiting(&self) -> MutexGuard<'_, HashMap<String, Waiting>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns what the interface of Exa would answer. The user can write anything into it, but only
    /// into their own conversation, where they can write anything anyway.
    pub async fn search(&self, page: &OpenPage<'_>, search: Value) -> Result<Value> {
        let (answer, answered) = oneshot::channel();
        let asked = Asked {
            id: random_id(),
            browser: self,
        };
        let waiting = Waiting {
            user: page.user,
            conversation: page.conversation.to_owned(),
            answer,
        };
        self.waiting().insert(asked.id.clone(), waiting);
        let data = json!({
            "id": asked.id,
            "url": format!("{}?tools={TOOL}", self.url),
            "body": {
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": TOOL, "arguments": search},
            },
        });
        let event = Event {
            name: "search",
            data,
        };
        page.events.send(event).await.context("the page is gone")?;
        let answer = timeout(TIME, answered).await;
        read(&answer.context("the page did not answer")??)
    }

    /// Whether this user was asked this.
    fn answer(&self, user: i64, conversation: &str, id: &str, answer: Answer) -> bool {
        let mut all = self.waiting();
        let is_right = |one: &Waiting| one.user == user && one.conversation == conversation;
        if !all.get(id).is_some_and(is_right) {
            return false;
        }
        let waiting = all.remove(id);
        drop(all);
        waiting.is_some_and(|waiting| waiting.answer.send(answer).is_ok())
    }
}

/// The answer of a tool of an MCP server, as JSON or as an event.
fn read(answer: &Answer) -> Result<Value> {
    match answer.status {
        200 => {}
        0 => bail!("the browser cannot reach it"),
        429 => bail!("the free searches of this user are used up for now"),
        status => bail!("status {status}"),
    }
    let mut lines = answer.text.lines();
    let json = lines.find_map(|line| line.strip_prefix("data:"));
    let message: Value = serde_json::from_str(json.unwrap_or(&answer.text))?;
    let result = &message["result"];
    let text = result["content"][0]["text"].as_str();
    let text = text.context("the answer has no text")?;
    if result["isError"] == true {
        let start: String = text.chars().take(200).collect();
        bail!("it refuses the search: {start}");
    }
    serde_json::from_str(text).context("the answer is not JSON")
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route(
            "/api/conversations/{id}/searches/{question}",
            post(take_answer),
        )
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn take_answer(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path((conversation, question)): Path<(String, String)>,
    body: Result<Json<Answer>, JsonRejection>,
) -> Result<StatusCode, Failure> {
    let Json(answer) = body.map_err(|_| Failure::BadRequest)?;
    let browser = app.web.as_ref().and_then(|web| web.browser());
    if browser.is_some_and(|browser| browser.answer(user.id, &conversation, &question, answer)) {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure::NotFound)
    }
}
