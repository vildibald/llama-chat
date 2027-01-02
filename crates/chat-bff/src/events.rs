//! What the browser gets while a model works: events, and why there is no result.

use std::{convert::Infallible, time::Duration};

use axum::response::{
    IntoResponse, Response,
    sse::{self, KeepAlive, Sse},
};
use futures_util::{Stream, stream};
use serde_json::{Value, json};
use tokio::{sync::mpsc::Receiver, time::timeout};

use crate::{
    auth::{self, Failure},
    db::User,
    llama_lb::AskError,
    state::App,
};

/// How often the browser gets a sign of life. Proxies often give up after a minute.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// `WebKitGTK`, which the desktop app has on Linux, can keep the last part of what it got until more
/// comes. So after an event, a comment follows if there is nothing else for that long. Otherwise a
/// question to the user would not show while the server waits for the answer.
const PUSH: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub struct Event {
    pub name: &'static str,
    pub data: Value,
}

impl Event {
    fn into_sse(self) -> sse::Event {
        sse::Event::default()
            .event(self.name)
            .data(self.data.to_string())
    }
}

/// Sends the events on until the last sender is gone.
pub fn respond(events: Receiver<Event>) -> Response {
    let stream = Sse::new(pushed(events)).keep_alive(KeepAlive::new().interval(KEEP_ALIVE));
    // Otherwise nginx collects the events before it sends them on.
    ([("x-accel-buffering", "no")], stream).into_response()
}

fn pushed(events: Receiver<Event>) -> impl Stream<Item = Result<sse::Event, Infallible>> {
    stream::unfold((events, false), |(mut events, is_new)| async move {
        let next = if is_new {
            timeout(PUSH, events.recv()).await
        } else {
            Ok(events.recv().await)
        };
        match next {
            Ok(event) => Some((Ok(event?.into_sse()), (events, true))),
            Err(_) => Some((Ok(sse::Event::default().comment("")), (events, false))),
        }
    })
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

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use tokio::{sync::mpsc, time::sleep};

    use super::*;

    #[tokio::test]
    async fn a_pause_pushes_the_last_event_on() {
        let (sender, events) = mpsc::channel(4);
        let event = |name| Event {
            name,
            data: json!(1),
        };
        let response = respond(events);
        let send = async move {
            sender.send(event("a")).await.unwrap();
            sender.send(event("b")).await.unwrap();
            sleep(PUSH * 4).await;
            sender.send(event("c")).await.unwrap();
        };
        let ((), body) = tokio::join!(send, to_bytes(response.into_body(), 1000));
        let text = String::from_utf8(body.unwrap().to_vec()).unwrap();
        let blocks: Vec<_> = text.split_terminator("\n\n").map(str::trim_end).collect();
        let expected = [
            "event: a\ndata: 1",
            "event: b\ndata: 1",
            ":",
            "event: c\ndata: 1",
        ];
        assert_eq!(blocks, expected);
    }
}
