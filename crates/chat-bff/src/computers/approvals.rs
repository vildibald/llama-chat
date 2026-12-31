//! Questions to the user whether a tool may run.

use std::sync::Arc;

use axum::{
    Extension, Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use tokio::sync::oneshot;

use super::{Body, Computers, lock};
use crate::{
    auth::{Failure, Session},
    db::random_id,
    state::App,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Once,
    Always,
    Deny,
}

pub struct Waiting {
    user: i64,
    conversation: String,
    decide: oneshot::Sender<Decision>,
}

/// A question that ends when it is dropped.
pub struct Question<'a> {
    pub id: String,
    computers: &'a Computers,
    decided: oneshot::Receiver<Decision>,
}

impl Question<'_> {
    /// Waits as long as it takes.
    pub async fn answer(mut self) -> Decision {
        (&mut self.decided).await.unwrap_or(Decision::Deny)
    }
}

impl Drop for Question<'_> {
    fn drop(&mut self) {
        lock(&self.computers.waiting).remove(&self.id);
    }
}

impl Computers {
    /// Nobody knows of the question until the page gets its id.
    pub fn ask(&self, user: i64, conversation: &str) -> Question<'_> {
        let (decide, decided) = oneshot::channel();
        let id = random_id();
        let waiting = Waiting {
            user,
            conversation: conversation.to_owned(),
            decide,
        };
        lock(&self.waiting).insert(id.clone(), waiting);
        Question {
            id,
            computers: self,
            decided,
        }
    }

    /// Whether there was this question to this user.
    fn decide(&self, user: i64, conversation: &str, id: &str, decision: Decision) -> bool {
        let mut all = lock(&self.waiting);
        let is_right = |one: &Waiting| one.user == user && one.conversation == conversation;
        if !all.get(id).is_some_and(is_right) {
            return false;
        }
        let waiting = all.remove(id);
        drop(all);
        waiting.is_some_and(|waiting| waiting.decide.send(decision).is_ok())
    }

    /// Lets everything run that a user is asked about.
    pub(super) fn allow_waiting(&self, user: i64) {
        let waiting = lock(&self.waiting)
            .extract_if(|_, one| one.user == user)
            .collect::<Vec<_>>();
        for (_, waiting) in waiting {
            // Whoever has stopped the answer does not wait any more.
            let _ = waiting.decide.send(Decision::Once);
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    decision: Decision,
}

pub async fn answer(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path((conversation, question)): Path<(String, String)>,
    body: Body<Answer>,
) -> Result<StatusCode, Failure> {
    let Json(Answer { decision }) = body.map_err(|_| Failure::BadRequest)?;
    let is_decided = app
        .computers
        .decide(user.id, &conversation, &question, decision);
    if is_decided {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure::NotFound)
    }
}
