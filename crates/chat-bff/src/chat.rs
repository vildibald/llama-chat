//! `POST /api/conversations/{id}/messages`: sends a message to the model and runs the tools that it
//! calls, see docs/chat.md.

mod completions;
pub mod names;
mod pictures;
mod responses;

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use axum::{
    Extension, Json, Router,
    extract::{
        DefaultBodyLimit, FromRequest, Multipart, Path, Request, State, multipart::MultipartError,
    },
    http::{StatusCode, header},
    middleware,
    response::Response,
    routing::post,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc::{self, Sender};

use self::pictures::Seen;
use crate::{
    auth::{self, Failure, Session},
    computers::{Decision, Offered},
    config::Secret,
    db::{Conversation, FileInfo, Preferred, Upload, User},
    documents::{self, Texts},
    events::{self, Event, Problem},
    keys,
    llama_lb::KeyError,
    media::{self, Ability, Kind, Order, tools::Choices},
    memory,
    skills::{self, Offer},
    sse::{Splitter, data},
    state::App,
    tools::{self, File, Output, Tool, Tools},
    web_search,
};

/// How often the model may call tools before it has to answer.
const MAX_ROUNDS: usize = 20;
/// The same for rounds that only control a desktop, where each click is one.
const MAX_STEPS: usize = 100;
const MAX_TITLE_CHARS: usize = 60;
/// What only the web page needs to know about an item.
pub const EXTRA: &str = "llama_chat";
/// The files of one message. For pictures, llama-lb takes requests of 32 MB by default, and base64 makes them
/// longer by a third.
const MAX_UPLOAD: usize = 20 << 20;
const MAX_FILE_NAME_CHARS: usize = 100;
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
        let found = media::find(models, model)?;
        let formats = found["api"].as_array();
        let has_responses = formats.is_some_and(|all| all.iter().any(|api| api == "responses"));
        Some(if has_responses {
            Self::Responses
        } else {
            Self::Completions
        })
    }

    fn request(
        self,
        model: &str,
        effort: Option<&str>,
        history: &[Value],
        tools: &[Tool],
    ) -> (&'static str, Value) {
        match self {
            Self::Responses => (
                responses::PATH,
                responses::body(model, effort, history, tools),
            ),
            Self::Completions => (
                completions::PATH,
                completions::body(model, effort, history, tools),
            ),
        }
    }

    fn reader(self) -> Box<dyn Reader> {
        match self {
            Self::Responses => Box::<responses::Responses>::default(),
            Self::Completions => Box::<completions::Completions>::default(),
        }
    }
}

/// How much a model in the list of llama-lb should think: as the user has chosen, if it can, or its
/// default. None leaves it to the engine, also with versions of llama-lb that do not list efforts.
fn effort<'a>(model: &'a Value, chosen: &'a str) -> Option<&'a str> {
    let known = model["reasoning_efforts"].as_array();
    if known.is_some_and(|all| all.iter().any(|effort| effort == chosen)) {
        return Some(chosen);
    }
    model["default_reasoning_effort"].as_str()
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Message {
    /// Without it, the last message gets the answer that it does not have yet.
    text: Option<String>,
    /// Replaces the answer to the last message.
    again: bool,
    /// The ids of pictures in the conversation that come with the message.
    pictures: Vec<String>,
    /// Sends the message to a model for pictures or videos, in place of that of the conversation.
    media: Option<Order>,
}

/// JSON, or a form with the JSON as `message` and pictures and documents as `file`.
async fn read(tools: &dyn Tools, request: Request) -> Result<(Message, Vec<Upload>), Failure> {
    let kind = request.headers().get(header::CONTENT_TYPE);
    let is_form = kind.is_some_and(|kind| kind.as_bytes().starts_with(b"multipart/form-data"));
    if !is_form {
        let body = Json::from_request(request, &()).await;
        let Json(message) = body.map_err(|error| too_large_or_bad(error.status()))?;
        return Ok((message, Vec::new()));
    }
    let failed = |error: MultipartError| too_large_or_bad(error.status());
    let form = Multipart::from_request(request, &()).await;
    let mut form = form.map_err(|_| Failure::BadRequest)?;
    let (mut message, mut files) = (None, Vec::new());
    let mut documents = Vec::new();
    while let Some(field) = form.next_field().await.map_err(failed)? {
        let name = field.name().unwrap_or_default().to_owned();
        let file_name = field.file_name().unwrap_or_default().to_owned();
        let content = field.bytes().await.map_err(failed)?;
        match name.as_str() {
            "message" => message = serde_json::from_slice(&content).ok(),
            "file" => {
                if let Some(file) = media::picture(&picture_name(&file_name), content.to_vec()) {
                    files.push(Upload::new(file, None));
                } else {
                    documents.push((file_name, content));
                }
            }
            _ => return Err(Failure::BadRequest),
        }
    }
    let message: Message = message.ok_or(Failure::BadRequest)?;
    if documents.len() > documents::MAX {
        return Err(Failure::TooManyFiles);
    }
    // Models for pictures have no use for them.
    if message.media.is_some() && !documents.is_empty() {
        return Err(Failure::NotAPicture);
    }
    for (name, content) in documents {
        let name = document_name(&name);
        let (file, text) = documents::read(tools, &name, content.into()).await?;
        files.push(Upload::new(file, Some(text)));
    }
    Ok((message, files))
}

pub fn too_large_or_bad(status: StatusCode) -> Failure {
    if status == StatusCode::PAYLOAD_TOO_LARGE {
        Failure::TooLarge
    } else {
        Failure::BadRequest
    }
}

/// The name of a picture without its end, which follows from the content.
fn picture_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    clean_name(name, "picture")
}

fn document_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    // The end tells what it is.
    let end = name.rfind('.').filter(|at| name.len() - at <= 12);
    let (name, end) = name.split_at(end.unwrap_or(name.len()));
    let end = end.chars().filter(|c| !c.is_control());
    clean_name(name, "file") + &end.collect::<String>()
}

/// Without a path.
fn clean_name(name: &str, usual: &str) -> String {
    let name = name.chars().filter(|c| !c.is_control());
    let name: String = name.take(MAX_FILE_NAME_CHARS).collect();
    let name = name.trim().trim_start_matches('.');
    if name.is_empty() { usual } else { name }.to_owned()
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/conversations/{id}/messages", post(send))
        .route("/api/conversations/{id}/name", post(names::name))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD + (1 << 20)))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

/// The API key of a user, and the models that it may use.
pub async fn access(app: &App, user: &User) -> Result<(Secret, Value), Failure> {
    let Some(key) = keys::of(app, user) else {
        return Err(auth::end_sessions(app, user).await);
    };
    match app.llama_lb.models(&key).await {
        Ok(models) => Ok((key, models)),
        Err(KeyError::Refused) => Err(auth::end_sessions(app, user).await),
        Err(KeyError::Other(error)) => Err(error.into()),
    }
}

/// Who answers a message.
enum Work {
    /// The model of the conversation.
    Chat(Format),
    Media(Order),
}

async fn send(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
    Path(id): Path<String>,
    request: Request,
) -> Result<Response, Failure> {
    let (message, uploads) = read(&*app.tools, request).await?;
    let conversation = app.db.conversation(user.id, &id).await?;
    let conversation = conversation.ok_or(Failure::NotFound)?;
    let lock = Lock::take(&app, &id).ok_or(Failure::Answering)?;

    let (key, models) = access(&app, &user).await?;
    let mut items = app.db.items(user.id, &id).await?;
    let again = message.again;
    let new = new_item(message, &uploads, &items)?;
    if let Some(item) = &new {
        items.push(item.clone());
    } else if again {
        let asked = items.iter().rposition(is_from_user);
        items.truncate(asked.ok_or(Failure::BadRequest)? + 1);
    } else {
        let last = items.last().ok_or(Failure::BadRequest)?;
        if last["type"] == "message" && last["role"] == "assistant" {
            return Err(Failure::BadRequest);
        }
    }
    let asked = items.iter().rfind(|item| is_from_user(item));
    let work = match asked.and_then(order_of) {
        Some(order) => {
            let model = media::find(&models, &order.model);
            let model = model.filter(|model| order.suits(model));
            model.ok_or(Failure::ModelNotFound)?;
            Work::Media(order)
        }
        None => Work::Chat(Format::of(&conversation.model, &models).ok_or(Failure::ModelNotFound)?),
    };
    let is_adding = !uploads.is_empty() || matches!(work, Work::Media(_));
    if is_adding && app.is_storage_full(user.id).await? {
        return Err(Failure::StorageFull);
    }
    if let Some(item) = &new {
        if !app.db.add_message(user.id, &id, item, &uploads).await? {
            return Err(Failure::NotFound);
        }
        let title = first_title(item);
        app.db.replace_title(user.id, &id, "", &title).await?;
    } else if again {
        app.db.remove_last_answer(user.id, &id).await?;
    }

    let preferred = app.db.preferred_models().await?;
    let (events, received) = mpsc::channel(32);
    let turn = Turn {
        app: Arc::clone(&app),
        user,
        key,
        conversation,
        models,
        preferred,
        items,
        events: events.clone(),
        desktops: Mutex::default(),
    };
    let question = new.filter(|_| !uploads.is_empty());
    // On its own, so that what there is of the answer is saved after the browser has left.
    app.answers.spawn(async move {
        if let Some(item) = question {
            // Now the browser can use the pictures again.
            let files = &item[EXTRA]["files"];
            turn.send("question", json!({"files": files})).await;
        }
        let last = match work {
            Work::Chat(format) => turn.run(format).await,
            Work::Media(order) => turn.make(order).await,
        };
        let last = last.unwrap_or_else(Problem::event);
        // Whoever sees the last event may send the next message.
        drop(lock);
        let _ = events.send(last).await;
    });
    Ok(events::respond(received))
}

/// A new message as it is stored. None if the last one is meant.
fn new_item(
    message: Message,
    uploads: &[Upload],
    items: &[Value],
) -> Result<Option<Value>, Failure> {
    let Message {
        text,
        again,
        pictures: ids,
        media,
    } = message;
    if text.is_none() && ids.is_empty() && media.is_none() && uploads.is_empty() {
        return Ok(None);
    }
    let known = pictures::all(items);
    let find = |id: &String| known.iter().find(|file| file.id == *id).cloned();
    let files: Option<Vec<FileInfo>> = ids.iter().map(find).collect();
    let mut files = files.ok_or(Failure::BadRequest)?;
    files.extend(uploads.iter().map(|upload| upload.info.clone()));
    let text = text.as_deref().unwrap_or_default().trim();
    let is_empty = text.is_empty() && files.is_empty();
    let pictures = files.iter().filter(|file| file.chars.is_none()).count();
    let fits = media
        .as_ref()
        .is_none_or(|order| order.fits(text, pictures));
    if again || is_empty || pictures > media::MAX_PICTURES || !fits {
        return Err(Failure::BadRequest);
    }
    let mut item = user_item(text);
    if !files.is_empty() {
        item[EXTRA]["files"] = json!(files);
    }
    if let Some(order) = media {
        item[EXTRA]["media"] = json!(order);
    }
    Ok(Some(item))
}

/// What a message wants, if it is not for a chat model.
fn order_of(item: &Value) -> Option<Order> {
    serde_json::from_value(item[EXTRA]["media"].clone()).ok()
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

/// The answer to one message, with all calls of tools.
struct Turn {
    app: Arc<App>,
    user: User,
    key: Secret,
    conversation: Conversation,
    /// The list of llama-lb.
    models: Value,
    /// Those of the admins, as they were at the beginning of the answer.
    preferred: Preferred,
    items: Vec<Value>,
    events: Sender<Event>,
    /// The desktops that the model has controlled.
    desktops: Mutex<Vec<Desktop>>,
}

/// A tool that controls a desktop.
struct Desktop {
    tool: Offered,
    /// The user has allowed it until the answer ends.
    is_allowed: bool,
}

impl Turn {
    fn desktops(&self) -> MutexGuard<'_, Vec<Desktop>> {
        self.desktops.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The models that the tools for pictures and videos should use.
    fn choices(&self) -> Choices<'_> {
        Choices {
            user: self.conversation.models(),
            preferred: Some(&self.preferred),
        }
    }

    /// Lets a model make pictures or a video. Returns the last event.
    async fn make(mut self, order: Order) -> Result<Event, Problem> {
        let made = tokio::select! {
            biased;
            problem = self.stopped() => return Err(problem),
            made = self.make_media(&order) => made?,
        };
        let files = self.keep(made.files).await;
        let shown = json!({"files": files, "videos": made.videos});
        let mut item = text_item("");
        item[EXTRA] = shown.clone();
        item[EXTRA]["model"] = order.model.into();
        self.save(vec![item]).await?;
        self.send("media", shown).await;
        self.done(End::Finished).await
    }

    async fn make_media(&self, order: &Order) -> Result<Output, Problem> {
        let asked = self.items.last().ok_or(Failure::BadRequest)?;
        let prompt = text_of(asked);
        let mut pictures = Vec::new();
        for info in pictures::files_of(asked) {
            let file = self.app.db.file(self.user.id, &info.id).await?;
            pictures.push(file.ok_or(Failure::NotFound)?);
        }
        let made = match order.kind {
            Kind::Image => {
                let llama_lb = &self.app.llama_lb;
                media::make_pictures(llama_lb, &self.key, order, &prompt, pictures, None)
                    .await
                    .map(|files| Output {
                        files,
                        ..Output::default()
                    })
            }
            Kind::Video => {
                let start = media::jobs::Start {
                    user: self.user.clone(),
                    key: self.key.clone(),
                    conversation: self.conversation.id.clone(),
                    order: order.clone(),
                    prompt,
                    first_frame: pictures.pop(),
                };
                media::jobs::start(&self.app, start).await.map(|id| Output {
                    videos: vec![id],
                    ..Output::default()
                })
            }
        };
        match made {
            Ok(output) => Ok(output),
            Err(error) => Err(Problem::refused(&self.app, &self.user, error).await),
        }
    }

    /// Lets the model of the conversation answer. Returns the last event.
    async fn run(mut self, format: Format) -> Result<Event, Problem> {
        let last = self.answer(format).await;
        let desktops = std::mem::take(&mut *self.desktops());
        for desktop in desktops {
            desktop.tool.end_answer().await;
        }
        last
    }

    async fn answer(&mut self, format: Format) -> Result<Event, Problem> {
        let model = media::find(&self.models, &self.conversation.model);
        let can_see = model.is_some_and(|model| media::abilities(model).contains(&Ability::See));
        let seen = if can_see {
            pictures::load(&self.app.db, self.user.id, &self.items).await?
        } else {
            Seen::new()
        };
        let (user, id) = (self.user.id, &self.conversation.id);
        let texts = pictures::texts(&self.app.db, user, id, &self.items).await?;
        let mut context = Context { seen, texts };
        let mut servers = self.app.tools.servers();
        servers.extend(self.app.computers.servers(user));
        let desktops = self.app.computers.desktops(user);
        if !can_see {
            servers.retain(|server| !desktops.contains(&server.name));
        }
        servers.extend(media::tools::server(&self.models, self.choices()));
        let messages: Vec<_> = self.items.iter().map(pictures::files_of).collect();
        if documents::is_cut(messages.iter().map(Vec::as_slice)) {
            servers.push(documents::server());
        }
        let remembers = memory::is_on(&self.app, &self.user);
        if remembers {
            servers.push(memory::server());
        }
        if self.app.web.is_some() {
            servers.push(web_search::server());
        }
        let app = Arc::clone(&self.app);
        let Conversation {
            tools_off: off,
            skills: pinned,
            ..
        } = self.conversation.clone();
        let on = tools::switched_on(servers, &off);
        let skills = &app.skills;
        let mut guide: Vec<_> = skills.pinned(&on, &pinned).into_iter().collect();
        // Only once for each answer, because with another beginning, the engine reads the whole
        // conversation again.
        if remembers && !off.iter().any(|name| name == memory::SERVER) {
            let notes = self.app.db.notes(user).await?;
            guide.extend(memory::explain(&notes));
        }
        let guide = (!guide.is_empty()).then(|| system_item(&guide.join("\n\n")));
        let (mut rounds, mut steps) = (0, 0);
        while rounds < MAX_ROUNDS && steps < MAX_STEPS {
            if can_see {
                pictures::update_screens(&self.app.db, user, &self.items, &mut context.seen)
                    .await?;
            }
            // A skill that was loaded brings its tools.
            let offer = skills.offer(on.clone(), &off, &pinned, &self.items);
            let mut reader = format.reader();
            // Whatever does not win is dropped, and with it the request to llama-lb.
            let end = tokio::select! {
                biased;
                problem = self.stopped() => Err(problem),
                end = self.ask(format, &offer.tools, guide.as_ref(), &context, &mut *reader) => end,
            };
            let mut items = reader.items();
            if !matches!(end, Ok(End::Finished)) {
                // These calls may be incomplete, and will not run.
                items.retain(|item| item["type"] != "function_call");
            }
            let calls: Vec<Call> = items.iter_mut().filter_map(Call::of).collect();
            let is_step = |call: &Call| {
                let server = call.name.split("__").next().unwrap_or_default();
                desktops.iter().any(|desktop| desktop == server)
            };
            if calls.iter().all(is_step) {
                steps += 1;
            } else {
                rounds += 1;
            }
            let results = self.run_tools(&offer, &calls, &context.texts).await;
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
    async fn ask(
        &self,
        format: Format,
        tools: &[Tool],
        guide: Option<&Value>,
        context: &Context,
        reader: &mut dyn Reader,
    ) -> Result<End, Problem> {
        let model = &self.conversation.model;
        let found = media::find(&self.models, model);
        let effort = found.and_then(|found| effort(found, &self.conversation.effort));
        let history = history(&self.items, context);
        let history: Vec<_> = guide.cloned().into_iter().chain(history).collect();
        let (path, body) = format.request(model, effort, &history, tools);
        let asked = self
            .app
            .llama_lb
            .ask(&self.key, path, &self.conversation.id, &body);
        let mut response = match asked.await {
            Ok(response) => response,
            Err(error) => return Err(Problem::refused(&self.app, &self.user, error).await),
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
    async fn run_tools(&self, offer: &Offer, calls: &[Call], texts: &Texts) -> Vec<Value> {
        let mut results = Vec::new();
        for call in calls {
            let shown = json!({"id": call.id, "name": call.name, "arguments": call.arguments});
            let mut output = tokio::select! {
                biased;
                _ = self.stopped() => Output::error("The user cancelled this call."),
                output = async {
                    self.send("tool_call", shown).await;
                    self.run_tool(offer, call, texts).await
                } => output,
            };
            self.drop_excess(call, &mut output).await;
            let Output {
                text,
                files,
                videos,
                model,
                sources,
                is_seen,
                is_error,
            } = output;
            // First, so that the browser can load them as soon as it knows of them.
            let files = self.keep(files).await;
            let mut extra = json!({"files": files, "is_error": is_error});
            if !videos.is_empty() {
                extra["videos"] = json!(videos);
            }
            if is_seen {
                extra["seen"] = true.into();
            }
            if let Some(model) = model {
                extra["model"] = model.into();
            }
            if !sources.is_empty() {
                extra["sources"] = json!(sources);
            }
            if !self.is_stopped() {
                let mut shown = extra.clone();
                shown["id"] = call.id.clone().into();
                shown["output"] = text.clone().into();
                self.send("tool_result", shown).await;
            }
            let mut item =
                json!({"type": "function_call_output", "call_id": call.id, "output": text});
            let is_plain = !is_error && files.is_empty() && videos.is_empty() && sources.is_empty();
            if !is_plain {
                item[EXTRA] = extra;
            }
            results.push(item);
        }
        results
    }

    /// Leaves out the files of an MCP server if the storage of the user is full. The built-in tools
    /// have checked that before they began.
    async fn drop_excess(&self, call: &Call, output: &mut Output) {
        if output.files.is_empty() || media::tools::is_built_in(&call.name) {
            return;
        }
        match self.app.is_storage_full(self.user.id).await {
            Ok(false) => {}
            Ok(true) => {
                output.files.clear();
                output.text = format!("{}\n{}", output.text, media::tools::STORAGE_FULL);
                output.is_error = true;
            }
            Err(error) => tracing::error!("{error:#}"),
        }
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

    async fn run_tool(&self, offer: &Offer, call: &Call, texts: &Texts) -> Output {
        if let Some(refusal) = offer.refusal(&call.name) {
            return Output::error(refusal);
        }
        match &call.parsed {
            Ok(arguments) if skills::is_built_in(&call.name) => {
                self.app.skills.call(&call.name, arguments)
            }
            Ok(arguments) if documents::is_built_in(&call.name) => {
                documents::call(arguments, &pictures::documents(&self.items), texts)
            }
            Ok(arguments) if documents::takes_file(&call.name) => {
                let (owner, tools) = ((&self.app.db, self.user.id), &*self.app.tools);
                let all = pictures::documents(&self.items);
                documents::call_with_file(owner, tools, &call.name, arguments.clone(), &all).await
            }
            Ok(arguments) if memory::is_built_in(&call.name) => {
                let (db, id) = (&self.app.db, &self.conversation.id);
                memory::call(db, &self.user, id, &call.name, arguments).await
            }
            Ok(arguments) if web_search::is_built_in(&call.name) => {
                let Some(web) = &self.app.web else {
                    return Output::error("There is no search on this server.");
                };
                let context = web_search::Context {
                    db: &self.app.db,
                    tools: &*self.app.tools,
                    items: &self.items,
                    documents: texts,
                    page: web_search::browser::OpenPage {
                        user: self.user.id,
                        conversation: &self.conversation.id,
                        events: &self.events,
                    },
                };
                web.call(context, &call.name, arguments).await
            }
            Ok(arguments) if media::tools::is_built_in(&call.name) => {
                let context = media::tools::Context {
                    app: &self.app,
                    user: &self.user,
                    key: &self.key,
                    conversation: &self.conversation.id,
                    models: &self.models,
                    choices: self.choices(),
                    pictures: &pictures::all(&self.items),
                };
                context.call(&call.name, arguments.clone()).await
            }
            Ok(arguments) => match self.app.computers.find(self.user.id, &call.name) {
                Some(tool) => self.run_on_computer(call, tool, arguments.clone()).await,
                None => self.app.tools.call(&call.name, arguments.clone()).await,
            },
            Err(error) => Output::error(format!(
                "The tool did not run, because its arguments are not a JSON object: {error}. \
                 They were: {}",
                call.arguments
            )),
        }
    }

    /// Runs a tool of the user, who has to allow it first.
    async fn run_on_computer(
        &self,
        call: &Call,
        tool: Offered,
        arguments: Map<String, Value>,
    ) -> Output {
        let db = &self.app.db;
        let is_same = |desktop: &Desktop| desktop.is_allowed && desktop.tool.is_same(&tool);
        let is_known = self.desktops().iter().any(is_same);
        let is_allowed = is_known
            || match tool.is_allowed(db).await {
                Ok(is_allowed) => is_allowed,
                Err(error) => {
                    tracing::error!("{error:#}");
                    false
                }
            };
        // What follows is for this answer.
        if tool.is_desktop() && !self.desktops().iter().any(|one| one.tool.is_same(&tool)) {
            self.desktops().push(Desktop {
                tool: tool.clone(),
                is_allowed: false,
            });
        }
        if !is_allowed {
            let computers = &self.app.computers;
            let question = computers.ask(self.user.id, &self.conversation.id);
            let mut shown = tool.shown();
            shown["id"] = question.id.clone().into();
            shown["call"] = call.id.clone().into();
            self.send("approval", shown).await;
            let decision = question.answer().await;
            if decision == Decision::Deny {
                return Output::error(
                    "The tool did not run, because the user did not allow it. Do not call it again \
                     for this. Ask the user how to go on.",
                );
            }
            if decision == Decision::Always
                && let Err(error) = tool.allow(db).await
            {
                // It asks again the next time.
                tracing::error!("{error:#}");
            }
            if decision == Decision::Once {
                let same = |one: &&mut Desktop| one.tool.is_same(&tool);
                if let Some(desktop) = self.desktops().iter_mut().find(same) {
                    desktop.is_allowed = true;
                }
            }
            self.send("approved", json!({"call": call.id})).await;
        }
        tool.call(arguments).await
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

/// What belongs to the messages of a conversation.
struct Context {
    seen: Seen,
    texts: Texts,
}

/// What the model gets to see of a conversation.
fn history(items: &[Value], context: &Context) -> Vec<Value> {
    let (all, documents) = (pictures::all(items), pictures::documents(items));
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
        let mut item = item.clone();
        pictures::explain(&mut item, &all, &context.seen, &documents, &context.texts);
        // A message without an answer. Many chat templates want the roles to alternate.
        if let Some(last) = history
            .last_mut()
            .filter(|last| is_from_user(last) && is_from_user(&item))
        {
            join(last, &item);
            continue;
        }
        history.push(item);
    }
    history
}

/// Makes one message of two. The text comes first, then all pictures.
fn join(first: &mut Value, second: &Value) {
    let mut joined = user_item(&format!("{}\n\n{}", text_of(first), text_of(second)));
    for item in [&*first, second] {
        let parts = item["content"].as_array().into_iter().flatten();
        let pictures = parts.filter(|part| part["type"] == "input_image").cloned();
        if let Some(content) = joined["content"].as_array_mut() {
            content.extend(pictures);
        }
    }
    *first = joined;
}

fn is_from_user(item: &Value) -> bool {
    item["type"] == "message" && item["role"] == "user"
}

fn user_item(text: &str) -> Value {
    json!({
        "type": "message", "role": "user", "content": [{"type": "input_text", "text": text}],
    })
}

/// Only for the model. It is not stored.
fn system_item(text: &str) -> Value {
    json!({
        "type": "message", "role": "system", "content": [{"type": "input_text", "text": text}],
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
pub fn text_of(item: &Value) -> String {
    text_in(&item["content"])
}

fn text_in(content: &Value) -> String {
    let parts = content.as_array().into_iter().flatten();
    parts.filter_map(|part| part["text"].as_str()).collect()
}

/// The title until a model has found a better one.
fn first_title(message: &Value) -> String {
    let text = text_of(message);
    if !text.is_empty() {
        return title(&text);
    }
    let files = pictures::files_of(message);
    let document = files.iter().find(|file| file.chars.is_some());
    title(document.map_or("Picture", |file| &file.name))
}

/// The first line of a text, shortened.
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
