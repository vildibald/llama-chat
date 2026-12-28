//! `POST /api/conversations/{id}/messages`: sends a message to the model and runs the tools that it
//! calls, see docs/chat.md.

mod completions;
mod responses;

use std::{
    collections::HashSet,
    sync::{Arc, MutexGuard, PoisonError},
    time::Duration,
};

use axum::{
    Extension, Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    middleware,
    response::{
        IntoResponse, Response,
        sse::{self, KeepAlive, Sse},
    },
    routing::post,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc::{self, Sender};
use tokio_stream::{StreamExt, wrappers::ReceiverStream};

use crate::{
    auth::{self, Failure, Session},
    config::Secret,
    db::{Conversation, FileInfo, User},
    keys,
    llama_lb::{AskError, KeyError},
    sse::{Splitter, data},
    state::App,
    tools::{self, File, Output, Tool},
};

/// How often the model may call tools before it has to answer.
const MAX_ROUNDS: usize = 20;
const MAX_TITLE_CHARS: usize = 60;
/// What only the web page needs to know about an item.
const EXTRA: &str = "llama_chat";
/// How often the browser gets a sign of life. Proxies often give up after a minute.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// A new part of an answer.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Text(String),
    Reasoning(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Finished,
    /// At the limit for its length.
    CutOff,
}

/// Collects an answer from the events of one API.
trait Reader: Send {
    /// What is new, or the message of an error.
    fn read(&mut self, event: &Value) -> Result<Vec<Piece>, String>;

    /// None until the answer is complete.
    fn end(&self) -> Option<End>;

    /// What there is so far, as input items of the Responses API.
    fn items(&self) -> Vec<Value>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Responses,
    Completions,
}

impl Format {
    /// What to use for a model in the list of llama-lb, if it is there. Versions of llama-lb
    /// before `api` do not say what a model has, and nearly every backend has Chat Completions.
    fn of(model: &str, models: &Value) -> Option<Self> {
        let models = models["data"].as_array()?;
        let found = models.iter().find(|entry| entry["id"] == model)?;
        let formats = found["api"].as_array();
        let has_responses = formats.is_some_and(|all| all.iter().any(|api| api == "responses"));
        Some(if has_responses {
            Self::Responses
        } else {
            Self::Completions
        })
    }

    fn request(self, model: &str, history: &[Value], tools: &[Tool]) -> (&'static str, Value) {
        match self {
            Self::Responses => (responses::PATH, responses::body(model, history, tools)),
            Self::Completions => (completions::PATH, completions::body(model, history, tools)),
        }
    }

    fn reader(self) -> Box<dyn Reader> {
        match self {
            Self::Responses => Box::<responses::Responses>::default(),
            Self::Completions => Box::<completions::Completions>::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    /// Without it, the last message gets the answer that it does not have yet.
    text: Option<String>,
    /// Replaces the answer to the last message.
    #[serde(default)]
    again: bool,
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/conversations/{id}/messages", post(send))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn send(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
    body: Result<Json<Message>, JsonRejection>,
) -> Result<Response, Failure> {
    let Json(message) = body.map_err(|_| Failure::BadRequest)?;
    let conversation = app.db.conversation(user.id, &id).await?;
    let conversation = conversation.ok_or(Failure::NotFound)?;
    let lock = Lock::take(&app, &id).ok_or(Failure::Answering)?;

    let Some(key) = keys::of(&app, &user) else {
        return Err(auth::end_sessions(&app, &user).await);
    };
    let models = match app.llama_lb.models(&key).await {
        Ok(models) => models,
        Err(KeyError::Refused) => return Err(auth::end_sessions(&app, &user).await),
        Err(KeyError::Other(error)) => return Err(error.into()),
    };
    let format = Format::of(&conversation.model, &models).ok_or(Failure::ModelNotFound)?;

    let mut items = app.db.items(user.id, &id).await?;
    match message.text.as_deref().map(str::trim) {
        Some(text) if !text.is_empty() && !message.again => {
            let item = user_item(text);
            let saved = app
                .db
                .append_items(user.id, &id, std::slice::from_ref(&item));
            if !saved.await? {
                return Err(Failure::NotFound);
            }
            app.db.set_first_title(user.id, &id, &title(text)).await?;
            items.push(item);
        }
        Some(_) => return Err(Failure::BadRequest),
        None if message.again => {
            let asked = items.iter().rposition(is_from_user);
            items.truncate(asked.ok_or(Failure::BadRequest)? + 1);
            app.db.remove_last_answer(user.id, &id).await?;
        }
        None => {
            let last = items.last().ok_or(Failure::BadRequest)?;
            if last["type"] == "message" && last["role"] == "assistant" {
                return Err(Failure::BadRequest);
            }
        }
    }

    let (events, received) = mpsc::channel(32);
    let turn = Turn {
        app: Arc::clone(&app),
        user,
        key,
        conversation,
        format,
        items,
        events: events.clone(),
    };
    // On its own, so that what there is of the answer is saved after the browser has left.
    app.answers.spawn(async move {
        let last = turn.run().await.unwrap_or_else(Problem::event);
        // Whoever sees the last event may send the next message.
        drop(lock);
        let _ = events.send(last).await;
    });
    let stream = ReceiverStream::new(received).map(Event::into_sse);
    let stream = Sse::new(stream).keep_alive(KeepAlive::new().interval(KEEP_ALIVE));
    // Otherwise nginx collects the events before it sends them on.
    Ok(([("x-accel-buffering", "no")], stream).into_response())
}

/// Makes sure that a conversation gets one answer at a time.
struct Lock {
    app: Arc<App>,
    id: String,
}

impl Lock {
    fn take(app: &Arc<App>, id: &str) -> Option<Self> {
        let is_new = Self::all(app).insert(id.to_owned());
        is_new.then(|| Self {
            app: Arc::clone(app),
            id: id.to_owned(),
        })
    }

    fn all(app: &App) -> MutexGuard<'_, HashSet<String>> {
        app.answering.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        Self::all(&self.app).remove(&self.id);
    }
}

/// For the browser.
#[derive(Debug)]
struct Event {
    name: &'static str,
    data: Value,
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

/// Why there is no complete answer.
#[derive(Debug)]
struct Problem {
    code: &'static str,
    /// From the engine, for the user to read.
    message: String,
}

impl Problem {
    const fn new(code: &'static str) -> Self {
        Self {
            code,
            message: String::new(),
        }
    }

    fn of_model(message: impl Into<String>) -> Self {
        Self {
            code: "model-failed",
            message: message.into(),
        }
    }

    fn event(self) -> Event {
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

/// The answer to one message, with all calls of tools.
struct Turn {
    app: Arc<App>,
    user: User,
    key: Secret,
    conversation: Conversation,
    format: Format,
    items: Vec<Value>,
    events: Sender<Event>,
}

impl Turn {
    /// The last event.
    async fn run(mut self) -> Result<Event, Problem> {
        let servers = self.app.tools.servers();
        let tools = tools::switched_on(servers, &self.conversation.tools_off);
        for _ in 0..MAX_ROUNDS {
            let mut reader = self.format.reader();
            // Whatever does not win is dropped, and with it the request to llama-lb.
            let end = tokio::select! {
                biased;
                problem = self.stopped() => Err(problem),
                end = self.ask(&tools, &mut *reader) => end,
            };
            let mut items = reader.items();
            if !matches!(end, Ok(End::Finished)) {
                // These calls may be incomplete, and will not run.
                items.retain(|item| item["type"] != "function_call");
            }
            let calls: Vec<Call> = items.iter_mut().filter_map(Call::of).collect();
            let results = self.run_tools(&tools, &calls).await;
            items.extend(results);
            self.save(items).await?;
            let end = end?;
            if calls.is_empty() {
                return self.done(end).await;
            }
            if self.is_stopped() {
                return Err(self.stopped().await);
            }
        }
        Err(Problem::new("too-many-steps"))
    }

    /// Waits until nobody wants the answer any more.
    async fn stopped(&self) -> Problem {
        tokio::select! {
            () = self.events.closed() => {}
            () = self.app.stop.cancelled() => {}
        }
        Problem::new("stopped")
    }

    fn is_stopped(&self) -> bool {
        self.events.is_closed() || self.app.stop.is_cancelled()
    }

    async fn send(&self, name: &'static str, data: Value) {
        // Fails when the browser has left, which `stopped` notices.
        let _ = self.events.send(Event { name, data }).await;
    }

    /// Gets one answer of the model.
    async fn ask(&self, tools: &[Tool], reader: &mut dyn Reader) -> Result<End, Problem> {
        let model = &self.conversation.model;
        let (path, body) = self.format.request(model, &history(&self.items), tools);
        let asked = self
            .app
            .llama_lb
            .ask(&self.key, path, &self.conversation.id, &body);
        let mut response = match asked.await {
            Ok(response) => response,
            Err(AskError::Refused) => {
                return Err(auth::end_sessions(&self.app, &self.user).await.into());
            }
            Err(AskError::ModelNotFound) => return Err(Failure::ModelNotFound.into()),
            Err(AskError::Busy) => return Err(Problem::new("model-busy")),
            Err(AskError::Other(message)) => return Err(Problem::of_model(message)),
        };
        let mut splitter = Splitter::default();
        loop {
            let chunk = match response.chunk().await {
                Ok(chunk) => chunk,
                // Nothing is missing.
                Err(_) if reader.end().is_some() => None,
                Err(error) => {
                    tracing::warn!("an answer of {model} broke off: {error:#}");
                    return Err(Problem::of_model(""));
                }
            };
            let is_last = chunk.is_none();
            let events = match chunk {
                Some(chunk) => splitter.push(&chunk),
                None => vec![splitter.finish()],
            };
            for event in events {
                self.pass_on(&event, reader).await?;
            }
            if is_last {
                return reader.end().ok_or_else(|| {
                    tracing::warn!("an answer of {model} has no end");
                    Problem::of_model("")
                });
            }
        }
    }

    async fn pass_on(&self, event: &[u8], reader: &mut dyn Reader) -> Result<(), Problem> {
        let Some(data) = data(event).filter(|data| !data.is_empty() && data != "[DONE]") else {
            return Ok(());
        };
        let event: Value = serde_json::from_str(&data).map_err(|error| {
            tracing::warn!("an event of a model is not valid JSON: {error}");
            Problem::of_model("")
        })?;
        for piece in reader.read(&event).map_err(Problem::of_model)? {
            let (name, delta) = match piece {
                Piece::Text(delta) => ("text", delta),
                Piece::Reasoning(delta) => ("reasoning", delta),
            };
            self.send(name, json!({"delta": delta})).await;
        }
        Ok(())
    }

    /// Runs the calls one after the other. Each one gets a result, because models do not accept a
    /// history where one is missing.
    async fn run_tools(&self, tools: &[Tool], calls: &[Call]) -> Vec<Value> {
        let mut results = Vec::new();
        for call in calls {
            let shown = json!({"id": call.id, "name": call.name, "arguments": call.arguments});
            let Output {
                text,
                files,
                is_error,
            } = tokio::select! {
                biased;
                _ = self.stopped() => Output::error("The user cancelled this call."),
                output = async {
                    self.send("tool_call", shown).await;
                    self.run_tool(tools, call).await
                } => output,
            };
            // First, so that the browser can load them as soon as it knows of them.
            let files = self.keep(files).await;
            if !self.is_stopped() {
                let shown =
                    json!({"id": call.id, "output": text, "files": files, "is_error": is_error});
                self.send("tool_result", shown).await;
            }
            let mut item =
                json!({"type": "function_call_output", "call_id": call.id, "output": text});
            if is_error || !files.is_empty() {
                item[EXTRA] = json!({"files": files, "is_error": is_error});
            }
            results.push(item);
        }
        results
    }

    /// Saves the files of a tool. One that cannot be saved is missing, but the answer goes on.
    async fn keep(&self, files: Vec<File>) -> Vec<FileInfo> {
        let mut kept = Vec::new();
        for file in files {
            let (db, id) = (&self.app.db, &self.conversation.id);
            match db.add_file(self.user.id, id, &file).await {
                Ok(Some(info)) => kept.push(info),
                // The user has deleted the conversation, which `save` will notice.
                Ok(None) => {}
                Err(error) => tracing::error!("a file of a tool is lost: {error:#}"),
            }
        }
        kept
    }

    async fn run_tool(&self, tools: &[Tool], call: &Call) -> Output {
        if !tools.iter().any(|tool| tool.name == call.name) {
            return Output::error(format!("There is no tool {:?}.", call.name));
        }
        match &call.parsed {
            Ok(arguments) => self.app.tools.call(&call.name, arguments.clone()).await,
            Err(error) => Output::error(format!(
                "The tool did not run, because its arguments are not a JSON object: {error}. \
                 They were: {}",
                call.arguments
            )),
        }
    }

    async fn save(&mut self, items: Vec<Value>) -> Result<(), Problem> {
        if items.is_empty() {
            return Ok(());
        }
        let (user, id) = (self.user.id, &self.conversation.id);
        if !self.app.db.append_items(user, id, &items).await? {
            // The user has deleted it during the answer.
            return Err(Failure::NotFound.into());
        }
        self.items.extend(items);
        Ok(())
    }

    async fn done(&self, end: End) -> Result<Event, Problem> {
        let (user, id) = (self.user.id, &self.conversation.id);
        let conversation = self.app.db.conversation(user, id).await?;
        let conversation = conversation.ok_or(Failure::NotFound)?;
        Ok(Event {
            name: "done",
            data: json!({"conversation": conversation, "cut_off": end == End::CutOff}),
        })
    }
}

/// A call of a tool by the model.
struct Call {
    id: String,
    name: String,
    /// As the model wrote them.
    arguments: String,
    parsed: Result<Map<String, Value>, serde_json::Error>,
}

impl Call {
    /// Also corrects arguments that are not an object in the item. Chat templates of some models
    /// parse them, and would refuse the conversation from then on.
    fn of(item: &mut Value) -> Option<Self> {
        if item["type"] != "function_call" {
            return None;
        }
        let field = |name: &str| item[name].as_str().unwrap_or_default().to_owned();
        let arguments = field("arguments");
        // Some engines send nothing for a tool without parameters.
        let parsed = if arguments.trim().is_empty() {
            Ok(Map::new())
        } else {
            serde_json::from_str(&arguments)
        };
        let call = Self {
            id: field("call_id"),
            name: field("name"),
            parsed,
            arguments,
        };
        if call.arguments.trim().is_empty() || call.parsed.is_err() {
            item["arguments"] = "{}".into();
        }
        Some(call)
    }
}

/// What the model gets to see of a conversation.
fn history(items: &[Value]) -> Vec<Value> {
    let turn = items.iter().rposition(is_from_user).unwrap_or_default();
    // Reasoning only matters while the model still works on the same message. After the last call,
    // it is from an answer that broke off.
    let is_call = |item: &Value| item["type"] == "function_call";
    let last_call = items.iter().rposition(is_call).unwrap_or_default();
    let mut history: Vec<Value> = Vec::new();
    for (position, item) in items.iter().enumerate() {
        if item["type"] == "reasoning" && !(turn..last_call).contains(&position) {
            continue;
        }
        // A message without an answer. Many chat templates want the roles to alternate.
        if let Some(last) = history
            .last_mut()
            .filter(|last| is_from_user(last) && is_from_user(item))
        {
            *last = user_item(&format!("{}\n\n{}", text_of(last), text_of(item)));
            continue;
        }
        let mut item = item.clone();
        if let Some(fields) = item.as_object_mut() {
            fields.remove(EXTRA);
        }
        history.push(item);
    }
    history
}

fn is_from_user(item: &Value) -> bool {
    item["type"] == "message" && item["role"] == "user"
}

fn user_item(text: &str) -> Value {
    json!({
        "type": "message", "role": "user", "content": [{"type": "input_text", "text": text}],
    })
}

fn text_item(text: &str) -> Value {
    json!({
        "type": "message", "role": "assistant",
        "content": [{"type": "output_text", "text": text, "annotations": []}],
    })
}

fn reasoning_item(text: &str) -> Value {
    json!({
        "type": "reasoning", "summary": [], "content": [{"type": "reasoning_text", "text": text}],
    })
}

fn call_item(id: &str, name: &str, arguments: &str) -> Value {
    json!({"type": "function_call", "call_id": id, "name": name, "arguments": arguments})
}

/// The text of a message.
fn text_of(item: &Value) -> String {
    let parts = item["content"].as_array().into_iter().flatten();
    parts.filter_map(|part| part["text"].as_str()).collect()
}

/// The first line of a message, shortened.
fn title(text: &str) -> String {
    let line = text.trim().lines().next().unwrap_or_default().trim_end();
    if line.chars().count() <= MAX_TITLE_CHARS {
        return line.to_owned();
    }
    let short: String = line.chars().take(MAX_TITLE_CHARS - 1).collect();
    format!("{}…", short.trim_end())
}

#[cfg(test)]
mod tests;
