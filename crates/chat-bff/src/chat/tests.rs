mod computers;
mod documents;
mod media;
mod memory;
mod names;
mod skills;
mod web;

use std::{sync::Mutex, time::Duration};

use axum::http::StatusCode;
use reqwest::Client;
use tokio::{sync::Notify, time::timeout};
use tokio_util::sync::CancellationToken;

use super::{completions::Completions, responses::Responses, *};
use crate::{
    config::{Config, Secret},
    db::{Change, now_ms},
    mcp::McpTools,
    testing::{self, LlamaLbMock, McpMock, Reply, TOKEN, TestApp, Then},
    tools::{self, Server, Tools},
};

const FORMATS: [Format; 2] = [Format::Responses, Format::Completions];

/// Adds numbers, fails or never ends.
#[derive(Default)]
struct Stub {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    /// `wait` was called.
    waiting: Arc<Notify>,
    /// `wait` was cancelled.
    cancelled: Arc<Notify>,
}

struct OnDrop(Arc<Notify>);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

impl Tools for Stub {
    fn servers(&self) -> Vec<Server> {
        let tool = |name: &str| Tool {
            name: name.into(),
            title: name.into(),
            description: format!("does {name}"),
            parameters: json!({"type": "object"}),
        };
        vec![Server {
            name: "stub".into(),
            online: true,
            tools: ["add", "fail", "wait"].map(tool).into(),
        }]
    }

    fn call<'a>(&'a self, name: &'a str, arguments: Map<String, Value>) -> tools::Call<'a> {
        let sum: i64 = arguments.values().filter_map(Value::as_i64).sum();
        let call = (name.to_owned(), arguments.into());
        self.calls.lock().unwrap().push(call);
        Box::pin(async move {
            match name {
                "add" => Output {
                    text: sum.to_string(),
                    ..Output::default()
                },
                "wait" => {
                    let _cancelled = OnDrop(Arc::clone(&self.cancelled));
                    self.waiting.notify_one();
                    std::future::pending().await
                }
                _ => Output::error("it broke"),
            }
        })
    }
}

struct Setup {
    llama_lb: LlamaLbMock,
    app: TestApp,
    url: String,
    http: Client,
    user: i64,
    chat: String,
}

type Events = Vec<(String, Value)>;

/// The events of an answer as they come.
struct Answer {
    response: reqwest::Response,
    splitter: Splitter,
    events: std::collections::VecDeque<(String, Value)>,
}

impl Answer {
    fn new(response: reqwest::Response) -> Self {
        Self {
            response,
            splitter: Splitter::default(),
            events: std::collections::VecDeque::new(),
        }
    }

    /// Skips the events before the next one with this name.
    async fn next(&mut self, wanted: &str) -> Value {
        let find = async {
            loop {
                while let Some((name, data)) = self.events.pop_front() {
                    if name == wanted {
                        return data;
                    }
                }
                let chunk = self.response.chunk().await.unwrap();
                let chunk = chunk.unwrap_or_else(|| panic!("there is no {wanted}"));
                for event in self.splitter.push(&chunk) {
                    let text = String::from_utf8(event).unwrap() + "\n\n";
                    self.events.extend(parse(&text));
                }
            }
        };
        timeout(Duration::from_secs(10), find).await.expect(wanted)
    }
}

impl Setup {
    /// With a conversation of ana, whose model has the format.
    async fn new(format: Format) -> Self {
        Self::with_tools(format, NONE).await
    }

    async fn with_tools(format: Format, tools: Option<impl Tools + 'static>) -> Self {
        Self::with(format, tools, |_| {}).await
    }

    async fn with(
        format: Format,
        tools: Option<impl Tools + 'static>,
        edit: impl FnOnce(&mut Config),
    ) -> Self {
        let llama_lb = LlamaLbMock::start().await;
        let api = match format {
            Format::Responses => json!(["openai", "responses"]),
            Format::Completions => json!(["openai"]),
        };
        llama_lb.lock().models = Some(json!({"data": [{"id": "other"}, {"id": "m", "api": api}]}));
        let mut app = testing::app(|config| {
            config.llama_lb.url.clone_from(&llama_lb.url);
            // Its tools would be in every request. It has tests of its own.
            config.memory.enabled = false;
            edit(config);
        })
        .await;
        if let Some(tools) = tools {
            Arc::get_mut(&mut app.app).unwrap().tools = Box::new(tools);
        }
        let db = &app.app.db;
        let mut user = 0;
        for (id, name) in [(2, "ben"), (1, "ana")] {
            user = db.ensure_user(id, name).await.unwrap();
            db.add_session(name, user, now_ms() + 60_000).await.unwrap();
        }
        let token = Secret::new(TOKEN.to_owned());
        keys::provision(&app.app, &token, user).await.unwrap();
        let chat = db
            .add_conversation(user, "", "m".into(), &[], &[])
            .await
            .unwrap()
            .id;
        let url = testing::start(&app).await;
        Self {
            llama_lb,
            app,
            url,
            http: Client::new(),
            user,
            chat,
        }
    }

    fn reply(&self, body: String) {
        self.reply_with(StatusCode::OK, body, Then::End);
    }

    fn reply_with(&self, status: StatusCode, body: String, then: Then) {
        let reply = Reply { status, body, then };
        self.llama_lb.lock().replies.push_back(reply);
    }

    async fn post(&self, who: &str, body: &Value) -> reqwest::Response {
        let url = format!("{}/api/conversations/{}/messages", self.url, self.chat);
        let request = self.http.post(url).json(body);
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat");
        request.send().await.unwrap()
    }

    /// Sends a message and waits for the last event.
    async fn send(&self, body: Value) -> Events {
        let response = self.post("ana", &body).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["content-type"], "text/event-stream");
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert_eq!(response.headers()["x-accel-buffering"], "no");
        let text = timeout(Duration::from_secs(10), response.text()).await;
        parse(&text.expect("the stream does not end").unwrap())
    }

    async fn say(&self, text: &str) -> Events {
        self.send(json!({"text": text})).await
    }

    async fn refused(&self, who: &str, body: Value) -> (u16, String) {
        let response = self.post(who, &body).await;
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap();
        (status, body["error"].as_str().unwrap().to_owned())
    }

    async fn get(&self, who: &str, path: &str) -> reqwest::Response {
        let request = self.http.get(format!("{}{path}", self.url));
        let request = request.header("cookie", format!("llama_chat_session={who}"));
        request.send().await.unwrap()
    }

    async fn file(&self, who: &str, id: &str) -> reqwest::Response {
        self.get(who, &format!("/api/files/{id}")).await
    }

    async fn items(&self) -> Vec<Value> {
        self.app.app.db.items(self.user, &self.chat).await.unwrap()
    }

    async fn change(&self, change: Change<'_>) {
        let db = &self.app.app.db;
        let changed = db.change_conversation(self.user, &self.chat, change);
        changed.await.unwrap().unwrap();
    }

    /// Waits until no answer is running.
    async fn settled(&self) {
        let is_settled = async {
            while !Lock::all(&self.app.app).is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let settled = timeout(Duration::from_secs(5), is_settled).await;
        settled.expect("the answer does not stop");
    }

    /// What was sent to the model as input or messages.
    fn asked(&self, at: usize) -> Value {
        let body = self.llama_lb.lock().asked[at].body.clone();
        let field = if body["input"].is_null() {
            "messages"
        } else {
            "input"
        };
        body[field].clone()
    }
}

const NONE: Option<Stub> = None;

fn parse(stream: &str) -> Events {
    let mut splitter = Splitter::default();
    let events = splitter.push(stream.as_bytes()).into_iter();
    let events = events.filter_map(|event| {
        let data = serde_json::from_str(&data(&event)?).unwrap();
        let text = String::from_utf8(event).unwrap();
        let name = text.lines().find_map(|line| line.strip_prefix("event: "));
        Some((name.unwrap().to_owned(), data))
    });
    events.collect()
}

fn names(events: &Events) -> Vec<&str> {
    events.iter().map(|(name, _)| name.as_str()).collect()
}

fn joined(events: &Events, name: &str) -> String {
    let events = events.iter().filter(|(found, _)| found == name);
    events
        .map(|(_, data)| data["delta"].as_str().unwrap())
        .collect()
}

fn sse(events: &[Value]) -> String {
    let events = events.iter().map(|event| format!("data: {event}\n\n"));
    events.collect::<Vec<_>>().concat()
}

/// The beginning of an answer, in two pieces.
fn partly(format: Format, text: &str) -> String {
    let half = text.floor_char_boundary(text.len() / 2);
    let halves = [&text[..half], &text[half..]];
    sse(&match format {
        Format::Responses => halves.map(|delta| {
            json!({"type": "response.output_text.delta", "output_index": 1, "delta": delta})
        }),
        Format::Completions => {
            halves.map(|delta| json!({"choices": [{"index": 0, "delta": {"content": delta}}]}))
        }
    })
}

/// A complete answer.
fn said(format: Format, text: &str) -> String {
    let end = match format {
        Format::Responses => sse(&[
            json!({"type": "response.completed", "response": {"output": [
                {"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "", "content":
                    [{"type": "reasoning_text", "text": "Hm."}], "status": "completed"},
                {"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
                    "content": [{"type": "output_text", "text": text, "annotations": []}]},
            ]}}),
        ]),
        Format::Completions => {
            sse(&[
                json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}),
                json!({"choices": [], "usage": {"total_tokens": 9}}),
            ]) + "data: [DONE]\n\n"
        }
    };
    thought(format) + &partly(format, text) + &end
}

fn thought(format: Format) -> String {
    sse(&[match format {
        Format::Responses => {
            json!({"type": "response.reasoning_text.delta", "output_index": 0, "delta": "Hm."})
        }
        Format::Completions => json!({"choices": [{"delta": {"reasoning_content": "Hm."}}]}),
    }])
}

/// An answer that calls tools, each given by its name and its arguments.
fn called(format: Format, calls: &[(&str, &str)]) -> String {
    let calls = calls.iter().enumerate();
    let end = match format {
        Format::Responses => {
            let calls = calls.map(|(i, (name, arguments))| {
                json!({"type": "function_call", "id": format!("fc_{i}"), "status": "completed",
                    "call_id": format!("c{i}"), "name": name, "arguments": arguments})
            });
            let reasoning = reasoning_item("Hm.");
            let output: Vec<_> = std::iter::once(reasoning).chain(calls).collect();
            sse(&[json!({"type": "response.completed", "response": {"output": output}})])
        }
        Format::Completions => {
            let mut chunks = Vec::new();
            for (i, (name, arguments)) in calls {
                let half = arguments.len() / 2;
                for call in [
                    json!({"index": i, "id": format!("c{i}"), "type": "function",
                        "function": {"name": name, "arguments": arguments[..half]}}),
                    json!({"index": i, "function": {"arguments": arguments[half..]}}),
                ] {
                    chunks.push(json!({"choices": [{"delta": {"tool_calls": [call]}}]}));
                }
            }
            chunks.push(json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}));
            sse(&chunks)
        }
    };
    thought(format) + &end
}

fn result(id: &str, output: &str) -> Value {
    json!({"type": "function_call_output", "call_id": id, "output": output})
}

/// As it is stored. The model does not get the mark.
fn failed(id: &str, output: &str) -> Value {
    let mut item = result(id, output);
    item[EXTRA] = json!({"files": [], "is_error": true});
    item
}

#[tokio::test]
async fn streams_an_answer_and_remembers_it() {
    for format in FORMATS {
        let setup = Setup::new(format).await;
        setup.reply(said(format, "Grüß dich 🦙!"));
        let events = setup.say("  Hi\nthere ").await;
        assert_eq!(names(&events), ["reasoning", "text", "text", "done"]);
        assert_eq!(joined(&events, "reasoning"), "Hm.");
        assert_eq!(joined(&events, "text"), "Grüß dich 🦙!");
        let done = &events[3].1;
        assert_eq!(done["cut_off"], false);
        assert_eq!(done["conversation"]["title"], "Hi");
        assert_eq!(
            setup.items().await,
            [
                user_item("Hi\nthere"),
                reasoning_item("Hm."),
                text_item("Grüß dich 🦙!"),
            ]
        );

        setup.reply(said(format, "Yes."));
        let events = setup.say("Again?").await;
        assert_eq!(events.last().unwrap().1["conversation"]["title"], "Hi");
        let expected = match format {
            Format::Responses => json!([
                user_item("Hi\nthere"),
                text_item("Grüß dich 🦙!"),
                user_item("Again?"),
            ]),
            Format::Completions => json!([
                {"role": "user", "content": "Hi\nthere"},
                {"role": "assistant", "content": "Grüß dich 🦙!"},
                {"role": "user", "content": "Again?"},
            ]),
        };
        assert_eq!(setup.asked(1), expected);
        let inner = setup.llama_lb.lock();
        let asked = &inner.asked[1];
        assert_eq!(asked.session, setup.chat);
        assert_eq!(asked.body["model"], "m");
        assert_eq!(asked.body["stream"], true);
        assert_eq!(asked.body.get("tools"), None);
        match format {
            Format::Responses => {
                assert_eq!(asked.path, "/v1/responses");
                assert_eq!(asked.body["store"], false);
            }
            Format::Completions => assert_eq!(asked.path, "/v1/chat/completions"),
        }
        drop(inner);
    }
}

#[tokio::test]
async fn runs_tools_until_the_model_answers() {
    for format in FORMATS {
        let stub = Stub::default();
        let calls = Arc::clone(&stub.calls);
        let setup = Setup::with_tools(format, Some(stub)).await;
        let two = [("add", r#"{"a":1,"b":2}"#), ("fail", "")];
        setup.reply(called(format, &two));
        setup.reply(said(format, "Three."));
        let events = setup.say("1 + 2?").await;
        assert_eq!(
            names(&events),
            [
                "reasoning",
                "tool_call",
                "tool_result",
                "tool_call",
                "tool_result",
                "reasoning",
                "text",
                "text",
                "done"
            ]
        );
        assert_eq!(
            events[1].1,
            json!({"id": "c0", "name": "add", "arguments": two[0].1})
        );
        let results = [
            json!({"id": "c0", "output": "3", "files": [], "is_error": false}),
            json!({"id": "c1", "output": "it broke", "files": [], "is_error": true}),
        ];
        assert_eq!([&events[2].1, &events[4].1], [&results[0], &results[1]]);
        let ran = calls.lock().unwrap().clone();
        assert_eq!(
            ran,
            [
                ("add".into(), json!({"a": 1, "b": 2})),
                ("fail".into(), json!({}))
            ]
        );
        let mut history = vec![
            user_item("1 + 2?"),
            reasoning_item("Hm."),
            call_item("c0", "add", two[0].1),
            call_item("c1", "fail", "{}"),
            result("c0", "3"),
            result("c1", "it broke"),
        ];
        let mut stored = history.clone();
        stored[5] = failed("c1", "it broke");
        assert_eq!(setup.items().await[..6], stored);

        let expected = match format {
            Format::Responses => json!(history),
            Format::Completions => json!([
                {"role": "user", "content": "1 + 2?"},
                {"role": "assistant", "content": null, "tool_calls": [
                    {"id": "c0", "type": "function", "function":
                        {"name": "add", "arguments": two[0].1}},
                    {"id": "c1", "type": "function", "function":
                        {"name": "fail", "arguments": "{}"}},
                ]},
                {"role": "tool", "tool_call_id": "c0", "content": "3"},
                {"role": "tool", "tool_call_id": "c1", "content": "it broke"},
            ]),
        };
        assert_eq!(setup.asked(1), expected);
        let tool = setup.llama_lb.lock().asked[0].body["tools"][0].clone();
        let function = match format {
            Format::Responses => &tool,
            Format::Completions => &tool["function"],
        };
        assert_eq!(tool["type"], "function");
        assert_eq!(function["name"], "add");
        assert_eq!(function["parameters"], json!({"type": "object"}));

        // Reasoning about an earlier message is not sent again.
        setup.reply(said(format, "Yes."));
        setup.say("Sure?").await;
        if format == Format::Responses {
            history.remove(1);
            history.extend([text_item("Three."), user_item("Sure?")]);
            assert_eq!(setup.asked(2), json!(history));
        }
    }
}

#[tokio::test]
async fn the_model_can_correct_a_wrong_call() {
    for format in FORMATS {
        let stub = Stub::default();
        let calls = Arc::clone(&stub.calls);
        let setup = Setup::with_tools(format, Some(stub)).await;
        let wrong = [("add", r#"{"a":1"#), ("add", "[1]"), ("nope", "{}")];
        setup.reply(called(format, &wrong));
        setup.reply(said(format, "Sorry."));
        let events = setup.say("Add").await;
        assert_eq!(events.last().unwrap().0, "done");
        assert_eq!(calls.lock().unwrap().len(), 0);
        let items = setup.items().await;
        assert_eq!(items[2], call_item("c0", "add", "{}"));
        assert_eq!(items[3], call_item("c1", "add", "{}"));
        for (item, part) in [(5, r#"{"a":1"#), (6, "not a JSON object"), (7, "no tool")] {
            let output = items[item]["output"].as_str().unwrap();
            assert!(output.contains(part), "{output}");
        }
    }
}

#[tokio::test]
async fn a_model_that_only_calls_tools_is_stopped() {
    let format = Format::Completions;
    let setup = Setup::with_tools(format, Some(Stub::default())).await;
    for _ in 0..MAX_ROUNDS {
        setup.reply(called(format, &[("add", "junk")]));
    }
    let events = setup.say("Go").await;
    let last = ("error".to_owned(), json!({"error": "too-many-steps"}));
    assert_eq!(events.last(), Some(&last));
    assert_eq!(setup.llama_lb.lock().asked.len(), MAX_ROUNDS);

    // It can go on from there.
    setup.reply(said(format, "Done."));
    let events = setup.send(json!({})).await;
    assert_eq!(events.last().unwrap().0, "done");
}

#[tokio::test]
async fn when_the_browser_leaves_the_model_stops_and_the_text_stays() {
    for format in FORMATS {
        let setup = Setup::new(format).await;
        setup.reply_with(StatusCode::OK, partly(format, "Once upon"), Then::Hang);
        let mut response = setup.post("ana", &json!({"text": "A story"})).await;
        let mut seen = String::new();
        while !seen.contains("upon") {
            let chunk = response.chunk().await.unwrap().unwrap();
            seen += str::from_utf8(&chunk).unwrap();
        }
        let again = setup.refused("ana", json!({"text": "More"})).await;
        assert_eq!(again, (409, "answering".into()));

        drop(response);
        let left = timeout(Duration::from_secs(5), setup.llama_lb.left.notified()).await;
        left.expect("the request goes on");
        setup.settled().await;
        let mut history = vec![user_item("A story"), text_item("Once upon")];
        assert_eq!(setup.items().await, history);

        setup.reply(said(format, "a time"));
        setup.say("Go on").await;
        history.push(user_item("Go on"));
        let sent = setup.asked(1);
        assert_eq!(sent.as_array().unwrap().len(), 3, "{sent}");
        assert_eq!(setup.items().await[..3], history);
    }
}

#[tokio::test]
async fn when_the_browser_leaves_a_running_tool_is_cancelled() {
    for format in FORMATS {
        let stub = Stub::default();
        let (waiting, cancelled) = (Arc::clone(&stub.waiting), Arc::clone(&stub.cancelled));
        let calls = Arc::clone(&stub.calls);
        let setup = Setup::with_tools(format, Some(stub)).await;
        setup.reply(called(format, &[("wait", "{}"), ("add", "{}")]));
        let response = setup.post("ana", &json!({"text": "Wait"})).await;
        waiting.notified().await;
        drop(response);
        let cancelled = timeout(Duration::from_secs(5), cancelled.notified()).await;
        cancelled.expect("the tool goes on");
        setup.settled().await;
        let items = setup.items().await;
        let text = "The user cancelled this call.";
        assert_eq!(items[4..], [failed("c0", text), failed("c1", text)]);
        assert_eq!(calls.lock().unwrap().len(), 1, "the second tool never ran");
        assert_eq!(setup.llama_lb.lock().asked.len(), 1);
    }
}

#[tokio::test]
async fn a_stop_of_the_server_ends_answers() {
    let setup = Setup::new(Format::Responses).await;
    let body = partly(Format::Responses, "Once upon");
    setup.reply_with(StatusCode::OK, body, Then::Hang);
    let mut response = setup.post("ana", &json!({"text": "A story"})).await;
    let mut seen = String::new();
    while !seen.contains("upon") {
        seen += str::from_utf8(&response.chunk().await.unwrap().unwrap()).unwrap();
    }
    let app = &setup.app.app;
    app.stop.cancel();
    app.answers.close();
    let ended = timeout(Duration::from_secs(5), app.answers.wait()).await;
    ended.expect("the answer goes on");
    let rest = response.text().await.unwrap();
    assert_eq!(parse(&rest).last().unwrap().1, json!({"error": "stopped"}));
    assert_eq!(setup.items().await[1], text_item("Once upon"));
}

#[tokio::test]
async fn errors_of_the_model_keep_what_was_said() {
    for format in FORMATS {
        let failure = match format {
            Format::Responses => {
                json!({"type": "response.failed", "response": {"error": {"message": "no memory"}}})
            }
            Format::Completions => json!({"error": {"message": "no memory"}}),
        };
        let start = || partly(format, "Well,");
        for (body, then, message) in [
            (start() + &sse(&[failure]), Then::End, "no memory"),
            (start(), Then::End, ""),
            (start(), Then::Break, ""),
            (start() + "data: junk\n\n", Then::End, ""),
        ] {
            let setup = Setup::new(format).await;
            setup.reply_with(StatusCode::OK, body, then);
            let events = setup.say("Hi").await;
            let mut expected = json!({"error": "model-failed"});
            if !message.is_empty() {
                expected["message"] = message.into();
            }
            assert_eq!(events.last().unwrap().1, expected);
            let items = setup.items().await;
            assert_eq!(items, [user_item("Hi"), text_item("Well,")]);
        }
    }
}

#[tokio::test]
async fn an_answer_can_be_cut_off() {
    for format in FORMATS {
        let end = match format {
            Format::Responses => json!({"type": "response.incomplete", "response": {}}),
            Format::Completions => json!({"choices": [{"delta": {}, "finish_reason": "length"}]}),
        };
        let setup = Setup::new(format).await;
        setup.reply(partly(format, "Too long") + &sse(&[end]));
        let events = setup.say("Hi").await;
        assert_eq!(events.last().unwrap().1["cut_off"], true);
        assert_eq!(setup.items().await[1], text_item("Too long"));
    }
}

#[tokio::test]
async fn a_message_without_an_answer_can_be_answered_later() {
    for format in FORMATS {
        let setup = Setup::new(format).await;
        let error = |message: &str| json!({"error": {"message": message}}).to_string();
        for (status, message, expected) in [
            (429, "busy", json!({"error": "model-busy"})),
            (404, "none", json!({"error": "model-not-found"})),
            (
                400,
                "too long",
                json!({"error": "model-failed", "message": "too long"}),
            ),
        ] {
            let status = StatusCode::from_u16(status).unwrap();
            setup.reply_with(status, error(message), Then::End);
            let body = if status == 429 {
                json!({"text": "Hi"})
            } else {
                json!({})
            };
            assert_eq!(setup.send(body).await, [("error".into(), expected)]);
        }
        assert_eq!(setup.items().await, [user_item("Hi")]);

        // Roles have to alternate, so both messages become one.
        setup.reply(said(format, "Yes?"));
        setup.say("Hello?").await;
        let expected = match format {
            Format::Responses => json!([user_item("Hi\n\nHello?")]),
            Format::Completions => json!([{"role": "user", "content": "Hi\n\nHello?"}]),
        };
        assert_eq!(setup.asked(3), expected);
        let answered = setup.refused("ana", json!({})).await;
        assert_eq!(answered, (400, "bad-request".into()));
    }
}

#[tokio::test]
async fn an_answer_can_be_replaced() {
    for format in FORMATS {
        let setup = Setup::with_tools(format, Some(Stub::default())).await;
        setup.reply(called(format, &[("add", "{}")]));
        setup.reply(said(format, "Bad"));
        setup.say("Hi").await;
        setup.reply(said(format, "Good"));
        let events = setup.send(json!({"again": true})).await;
        assert_eq!(joined(&events, "text"), "Good");
        assert_eq!(setup.asked(2), setup.asked(0));
        let items = setup.items().await;
        assert_eq!(
            items,
            [user_item("Hi"), reasoning_item("Hm."), text_item("Good")]
        );
    }
}

#[tokio::test]
async fn a_refused_key_ends_the_session() {
    let setup = Setup::new(Format::Responses).await;
    setup.reply_with(StatusCode::UNAUTHORIZED, String::new(), Then::End);
    let events = setup.say("Hi").await;
    assert_eq!(events[0].1, json!({"error": "not-logged-in"}));
    let refused = setup.refused("ana", json!({"text": "Hi"})).await;
    assert_eq!(refused, (401, "not-logged-in".into()));

    // Already when looking for the model.
    let setup = Setup::new(Format::Responses).await;
    setup.llama_lb.lock().keys.clear();
    let refused = setup.refused("ana", json!({"text": "Hi"})).await;
    assert_eq!(refused, (401, "not-logged-in".into()));
    assert_eq!(setup.items().await, Vec::<Value>::new());
}

#[tokio::test]
async fn wrong_requests_send_nothing() {
    let setup = Setup::new(Format::Responses).await;
    for body in [
        json!({}),
        json!({"text": " \n"}),
        json!({"typo": 1}),
        json!({"again": true}),
        json!({"again": true, "text": "Hi"}),
    ] {
        let refused = setup.refused("ana", body.clone()).await;
        assert_eq!(refused, (400, "bad-request".into()), "{body}");
    }
    let hi = || json!({"text": "Hi"});
    let refused = setup.refused("ben", hi()).await;
    assert_eq!(refused, (404, "not-found".into()));
    let refused = setup.refused("nobody", hi()).await;
    assert_eq!(refused, (401, "not-logged-in".into()));
    setup.llama_lb.lock().models = Some(json!({"data": []}));
    let refused = setup.refused("ana", hi()).await;
    assert_eq!(refused, (404, "model-not-found".into()));
    assert_eq!(setup.items().await, Vec::<Value>::new());
    assert!(setup.llama_lb.lock().asked.is_empty());
    assert!(Lock::all(&setup.app.app).is_empty());
}

#[tokio::test]
async fn a_conversation_can_be_deleted_during_an_answer() {
    let stub = Stub::default();
    let waiting = Arc::clone(&stub.waiting);
    let format = Format::Completions;
    let setup = Setup::with_tools(format, Some(stub)).await;
    let body = partly(format, "Well");
    setup.reply_with(StatusCode::OK, called(format, &[("wait", "{}")]), Then::End);
    setup.reply(body);
    let response = setup.post("ana", &json!({"text": "Hi"})).await;
    waiting.notified().await;
    let db = &setup.app.app.db;
    assert!(
        db.delete_conversation(setup.user, &setup.chat)
            .await
            .unwrap()
    );
    drop(response);
    setup.settled().await;
    assert_eq!(setup.items().await, Vec::<Value>::new());
    assert_eq!(setup.llama_lb.lock().asked.len(), 1);
}

#[test]
fn chooses_the_format() {
    let models = json!({"data": [
        {"id": "old"}, {"id": "chat", "api": ["openai", "anthropic"]},
        {"id": "both", "api": ["openai", "responses"]},
    ]});
    for (model, format) in [
        ("old", Some(Format::Completions)),
        ("chat", Some(Format::Completions)),
        ("both", Some(Format::Responses)),
        ("none", None),
    ] {
        assert_eq!(Format::of(model, &models), format, "{model}");
    }
}

#[tokio::test]
async fn the_model_thinks_as_much_as_chosen() {
    let all = json!(["none", "low", "high"]);
    for format in [Format::Responses, Format::Completions] {
        let setup = Setup::new(format).await;
        for (chosen, efforts, default, expected) in [
            ("low", &all, json!("high"), json!("low")),
            // The conversation had another model before.
            ("max", &all, json!("high"), json!("high")),
            ("", &all, json!("high"), json!("high")),
            ("", &all, Value::Null, Value::Null),
            ("low", &Value::Null, Value::Null, Value::Null),
        ] {
            {
                let mut inner = setup.llama_lb.lock();
                let model = &mut inner.models.as_mut().unwrap()["data"][1];
                model["reasoning_efforts"] = efforts.clone();
                model["default_reasoning_effort"] = default;
                inner.asked.clear();
            }
            let change = Change {
                effort: Some(chosen),
                ..Change::default()
            };
            setup.change(change).await;
            setup.reply(said(format, "Good"));
            setup.say("Hi").await;
            let body = setup.llama_lb.lock().asked[0].body.clone();
            let sent = match format {
                Format::Responses => &body["reasoning"]["effort"],
                Format::Completions => &body["reasoning_effort"],
            };
            assert_eq!(*sent, expected, "{chosen} {efforts}");
            let fields = ["reasoning", "reasoning_effort"];
            let count = fields.iter().filter(|name| body.get(**name).is_some());
            assert_eq!(count.count(), usize::from(!expected.is_null()));
        }
    }
}

#[test]
fn reads_the_differences_between_engines() {
    // No id, no position, and reasoning under another name together with text.
    let mut reader = Completions::default();
    let delta = json!({"reasoning": "r", "content": "t", "tool_calls": [
        {"function": {"name": "a", "arguments": ""}}, {"function": {"name": "b"}},
    ]});
    let chunk = json!({"error": null, "choices": [{"delta": delta}]});
    let pieces = reader.read(&chunk).unwrap();
    assert_eq!(pieces.len(), 2);
    let items = reader.items();
    assert_eq!(items[0], reasoning_item("r"));
    assert_eq!(
        (&items[2]["name"], &items[3]["name"]),
        (&json!("a"), &json!("b"))
    );
    let id = |at: usize| items[at]["call_id"].as_str().unwrap().to_owned();
    assert!(id(2).starts_with("call_") && id(2) != id(3));

    // The last event does not repeat the items.
    let mut reader = Responses::default();
    let sealed = json!({"type": "reasoning", "id": "x", "encrypted_content": "abc"});
    for event in [
        json!({"type": "response.output_item.done", "output_index": 0, "item": sealed}),
        json!({"type": "response.output_text.delta", "output_index": 1, "delta": "Hi"}),
        json!({"type": "response.completed", "response": {"output": []}}),
    ] {
        reader.read(&event).unwrap();
    }
    assert_eq!(reader.end(), Some(End::Finished));
    let reasoning =
        json!({"type": "reasoning", "summary": [], "content": [], "encrypted_content": "abc"});
    assert_eq!(reader.items(), [reasoning, text_item("Hi")]);
    let error = reader.read(&json!({"type": "error", "message": "flat"}));
    assert_eq!(error.unwrap_err(), "flat");
}

#[test]
fn titles_are_short() {
    assert_eq!(title(" One\r\ntwo"), "One");
    let long = title(&"ä".repeat(61));
    assert_eq!(long.chars().count(), 60);
    assert!(long.ends_with('…'));
    assert_eq!(title(&"ä".repeat(60)), "ä".repeat(60));
}

/// With the servers `docs` and `web`, whose tools are known already.
#[allow(
    clippy::significant_drop_tightening,
    reason = "connections that live until the end of their test hold up nothing"
)]
async fn with_servers(format: Format, edit: impl FnOnce(&mut Config)) -> (Setup, McpMock, McpMock) {
    let docs = McpMock::start(&["picture", "page"]).await;
    let web = McpMock::start(&["search", "fail"]).await;
    let servers = [("docs", &docs), ("web", &web)];
    let config = servers.map(|(name, mock)| (name.to_owned(), mock.config.clone()));
    let tools = McpTools::start(&config.into(), &CancellationToken::new()).unwrap();
    let all_online = async {
        while !tools.servers().iter().all(|server| server.online) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let online = timeout(Duration::from_secs(10), all_online).await;
    online.expect("the servers are not found");
    let setup = Setup::with(format, Some(tools), edit).await;
    (setup, docs, web)
}

#[tokio::test]
async fn results_of_mcp_servers_reach_the_model_and_files_the_user() {
    for format in FORMATS {
        let (setup, docs, _web) = with_servers(format, |_| {}).await;
        let calls = [
            ("docs__picture", r#"{"n":1}"#),
            ("web__fail", "{}"),
            ("docs__page", "{}"),
        ];
        setup.reply(called(format, &calls));
        setup.reply(said(format, "Look."));
        let events = setup.say("Draw").await;
        assert_eq!(events.last().unwrap().0, "done");
        assert_eq!(docs.lock().calls[0].1, json!({"n": 1}));
        let results: Vec<_> = events
            .iter()
            .filter(|(name, _)| name == "tool_result")
            .map(|(_, data)| data)
            .collect();
        let picture = &results[0]["files"][0];
        assert_eq!(picture["name"], "picture-1.png");
        assert_eq!(
            (&picture["mime"], &picture["size"]),
            (&json!("image/png"), &json!(3))
        );
        assert_eq!(results[1]["is_error"], true);

        // The model gets the text, and nothing that is only for the page.
        let sent = setup.asked(1).to_string();
        for part in ["Drawn.", "You cannot see it.", "it broke"] {
            assert!(sent.contains(part), "{sent}");
        }
        assert!(
            !sent.contains("llama_chat") && !sent.contains("QUJD"),
            "{sent}"
        );
        let items = setup.items().await;
        let stored: Vec<_> = items.iter().map(|item| &item[EXTRA]).collect();
        assert_eq!(stored[5]["files"], results[0]["files"]);
        assert_eq!(stored[6]["is_error"], true);

        let id = |result: usize| results[result]["files"][0]["id"].as_str().unwrap();
        let shown = setup.file("ana", id(0)).await;
        assert_eq!(shown.status(), 200);
        let headers = shown.headers().clone();
        assert_eq!(headers["content-type"], "image/png");
        assert_eq!(
            headers["content-disposition"],
            "inline; filename*=UTF-8''picture-1.png"
        );
        assert_eq!(headers["x-content-type-options"], "nosniff");
        assert_eq!(
            headers["content-security-policy"],
            "default-src 'none'; sandbox"
        );
        assert_eq!(shown.bytes().await.unwrap(), "ABC");
        let page = setup.file("ana", id(2)).await;
        assert_eq!(page.headers()["content-type"], "application/octet-stream");
        assert_eq!(
            page.headers()["content-disposition"],
            "attachment; filename*=UTF-8''My%20page.html"
        );
        assert_eq!(setup.file("ben", id(0)).await.status(), 404);
        assert_eq!(setup.file("nobody", id(0)).await.status(), 401);
    }
}

#[tokio::test]
async fn files_go_with_their_answer_and_their_conversation() {
    let format = Format::Completions;
    let (setup, ..) = with_servers(format, |_| {}).await;
    let mut ids = Vec::new();
    for body in [
        json!({"text": "One"}),
        json!({"text": "Two"}),
        json!({"again": true}),
    ] {
        setup.reply(called(format, &[("docs__picture", "{}")]));
        setup.reply(said(format, "Look."));
        let events = setup.send(body).await;
        let result = events.iter().find(|(name, _)| name == "tool_result");
        let id = &result.unwrap().1["files"][0]["id"];
        ids.push(id.as_str().unwrap().to_owned());
    }
    let mut found = Vec::new();
    for id in &ids {
        found.push(setup.file("ana", id).await.status().as_u16());
    }
    assert_eq!(found, [200, 404, 200]);
    let db = &setup.app.app.db;
    db.delete_conversation(setup.user, &setup.chat)
        .await
        .unwrap();
    assert_eq!(setup.file("ana", &ids[0]).await.status(), 404);
    assert_eq!(setup.file("ana", &ids[2]).await.status(), 404);
}

#[tokio::test]
async fn files_of_servers_are_left_out_when_the_storage_is_full() {
    let format = Format::Completions;
    let limit = |config: &mut Config| config.limits.storage_mb_per_user = 1;
    let (setup, ..) = with_servers(format, limit).await;
    let large = File {
        name: "large".into(),
        mime: "image/png".into(),
        content: vec![0; 1 << 20],
    };
    setup.reply(said(format, "Ok."));
    setup.say("One").await;
    let db = &setup.app.app.db;
    let added = db.add_file(setup.user, &setup.chat, &large).await;
    added.unwrap().unwrap();

    setup.reply(called(
        format,
        &[("docs__picture", "{}"), ("docs__other", "{}")],
    ));
    setup.reply(said(format, "Sorry."));
    let events = setup.say("Two").await;
    assert_eq!(events.last().unwrap().0, "done");
    let result = events.iter().find(|(name, _)| name == "tool_result");
    let result = &result.unwrap().1;
    assert_eq!(
        (&result["files"], &result["is_error"]),
        (&json!([]), &json!(true))
    );
    let sent = setup.asked(2).to_string();
    assert!(sent.contains("The storage of the user is full"), "{sent}");
}

#[tokio::test]
async fn tools_can_be_switched_off() {
    let format = Format::Responses;
    let (setup, docs, _web) = with_servers(format, |_| {}).await;
    let list = setup.get("ana", "/api/tools").await;
    assert_eq!(setup.get("nobody", "/api/tools").await.status(), 401);
    let list: Value = list.json().await.unwrap();
    let server = &list["servers"][0];
    assert_eq!(
        (&server["name"], &server["online"]),
        (&json!("docs"), &json!(true))
    );
    let expected = json!({
        "name": "docs__picture", "title": "picture", "description": "does picture",
    });
    assert_eq!(server["tools"][0], expected);

    let off = ["docs".to_owned(), "web__fail".to_owned()];
    let changed = setup.change(Change {
        tools_off: Some(&off),
        ..Change::default()
    });
    changed.await;
    setup.reply(called(format, &[("docs__picture", "{}")]));
    setup.reply(said(format, "No."));
    setup.say("Draw").await;
    let sent = setup.llama_lb.lock().asked[0].body["tools"].clone();
    let names: Vec<_> = sent
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| &tool["name"])
        .collect();
    assert_eq!(names, ["web__search"]);
    assert!(setup.asked(1).to_string().contains("There is no tool"));
    assert_eq!(docs.lock().calls, []);
}
