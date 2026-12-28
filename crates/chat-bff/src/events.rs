//! What the browser gets while a model works: events, and why there is no result.

use std::time::Duration;

use axum::response::{
    IntoResponse, Response,
    sse::{self, KeepAlive, Sse},
};
use serde_json::{Value, json};
use tokio::sync::mpsc::Receiver;
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

use crate::{
    auth::{self, Failure},
    db::User,
    llama_lb::AskError,
    state::App,
};

/// How often the browser gets a sign of life. Proxies often give up after a minute.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub struct Event {
    pub name: &'static str,
    pub data: Value,
}

impl Event {
    #[allow(
        clippy::unnecessary_wraps,
        reason = "axum wants a stream that can fail"
    )]
    fn into_sse(self) -> Result<sse::Event, axum::Error> {
        Ok(sse::Event::default()
            .event(self.name)
            .data(self.data.to_string()))
    }
}

/// Sends the events on until the last sender is gone.
pub fn respond(events: Receiver<Event>) -> Response {
    let stream = ReceiverStream::new(events).map(Event::into_sse);
    let stream = Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE));
    // Otherwise nginx collects the events before it sends them on.
    ([("x-accel-buffering", "no")], stream).into_response()
}

/// Why there is no complete answer.
#[derive(Debug)]
pub struct Problem {
    code: &'static str,
    /// From the engine, for the user to read.
    message: String,
}

impl Problem {
    pub const fn new(code: &'static str) -> Self {
        Self {
            code,
            message: String::new(),
        }
    }

    pub fn of_model(message: impl Into<String>) -> Self {
        Self {
            code: "model-failed",
            message: message.into(),
        }
    }

    /// Why llama-lb did not let a model work.
    pub async fn refused(app: &App, user: &User, error: AskError) -> Self {
        match error {
            AskError::Refused => auth::end_sessions(app, user).await.into(),
            AskError::NotFound => Failure::ModelNotFound.into(),
            AskError::Busy => Self::new("model-busy"),
            AskError::Other(message) => Self::of_model(message),
        }
    }

    pub fn event(self) -> Event {
        let mut data = json!({"error": self.code});
        if !self.message.is_empty() {
            data["message"] = self.message.into();
        }
        Event {
            name: "error",
            data,
        }
    }
}

impl From<Failure> for Problem {
    fn from(failure: Failure) -> Self {
        Self::new(failure.code())
    }
}

impl From<anyhow::Error> for Problem {
    fn from(error: anyhow::Error) -> Self {
        Failure::from(error).into()
    }
}
