//! The tools on the computers of users ask before they run.

use tokio::task::JoinHandle;

use super::*;

const DRAW: &str = "pc-blender__draw";

struct Computer {
    setup: Setup,
    mock: McpMock,
    _open: JoinHandle<()>,
}

/// The events of an answer as they come.
struct Answer {
    response: reqwest::Response,
    splitter: Splitter,
    events: std::collections::VecDeque<(String, Value)>,
}

impl Answer {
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

impl Computer {
    /// Ana has a computer with Blender.
    async fn new() -> Self {
        let setup = Setup::with(Format::Responses, NONE, |config| {
            config.computers.enabled = true;
        })
        .await;
        let mock = McpMock::start(&["draw"]).await;
        let db = &setup.app.app.db;
        let code = db.add_pairing_code(setup.user, now_ms() + 60_000);
        let token = db.pair(&code.await.unwrap(), "pc").await.unwrap().unwrap();
        let open = mock.connect(&setup.url, &token, "blender").await.unwrap();
        let computer = Self {
            setup,
            mock,
            _open: open,
        };
        computer.until(|tool| tool.is_some()).await;
        computer
    }

    /// Waits until the description of the tool is right.
    async fn until(&self, is_right: impl Fn(Option<&str>) -> bool + Send + Sync) {
        let computers = &self.setup.app.app.computers;
        let waited = async {
            loop {
                let servers = computers.servers(self.setup.user);
                let tool = servers.iter().flat_map(|server| &server.tools).next();
                if is_right(tool.map(|tool| tool.description.as_str())) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(10), waited).await.unwrap();
    }

    /// The model calls the tool, and then says something.
    async fn begin(&self) -> Answer {
        let setup = &self.setup;
        setup.reply(called(Format::Responses, &[(DRAW, r#"{"n": 1}"#)]));
        setup.reply(said(Format::Responses, "Done."));
        let response = setup.post("ana", &json!({"text": "Draw"})).await;
        assert_eq!(response.status(), 200);
        Answer {
            response,
            splitter: Splitter::default(),
            events: std::collections::VecDeque::new(),
        }
    }

    async fn put(&self, who: &str, method: &str, path: &str, body: Value) -> u16 {
        let request = self
            .setup
            .http
            .request(method.parse().unwrap(), format!("{}{path}", self.setup.url));
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat");
        let response = request.json(&body).send().await.unwrap();
        response.status().as_u16()
    }

    async fn decide(&self, who: &str, question: &Value, decision: &str) -> u16 {
        let path = format!(
            "/api/conversations/{}/approvals/{}",
            self.setup.chat,
            question["id"].as_str().unwrap()
        );
        self.put(who, "POST", &path, json!({"decision": decision}))
            .await
    }

    async fn yolo(&self, on: bool) {
        let path = "/api/computers/yolo";
        assert_eq!(self.put("ana", "PUT", path, json!({"on": on})).await, 204);
    }

    fn calls(&self) -> usize {
        self.mock.lock().calls.len()
    }

    /// Lets the model call the tool, which must not ask.
    async fn runs_at_once(&self) {
        let mut answer = self.begin().await;
        let result = answer.next("tool_result").await;
        assert_eq!(result["output"], "draw ran");
        answer.next("done").await;
    }

    /// The same, but the tool has to ask, and the answer is no.
    async fn asks(&self) {
        let calls = self.calls();
        let mut answer = self.begin().await;
        let question = answer.next("approval").await;
        assert_eq!(self.decide("ana", &question, "deny").await, 204);
        let result = answer.next("tool_result").await;
        assert_eq!(result["is_error"], true);
        answer.next("done").await;
        assert_eq!(self.calls(), calls);
    }
}

#[tokio::test]
async fn runs_after_the_user_has_allowed_it() {
    let computer = Computer::new().await;
    let mut answer = computer.begin().await;
    answer.next("tool_call").await;
    let question = answer.next("approval").await;
    assert_eq!(question["call"], "c0");
    assert_eq!(
        (&question["computer"], &question["tool"]),
        (&json!("pc"), &json!("draw"))
    );
    assert_eq!(computer.calls(), 0);

    assert_eq!(computer.decide("ben", &question, "once").await, 404);
    let wrong = json!({"id": "x"});
    assert_eq!(computer.decide("ana", &wrong, "once").await, 404);
    assert_eq!(computer.decide("ana", &question, "maybe").await, 400);
    let elsewhere = format!(
        "/api/conversations/x/approvals/{}",
        question["id"].as_str().unwrap()
    );
    let body = json!({"decision": "once"});
    let status = computer.put("ana", "POST", &elsewhere, body).await;
    assert_eq!(status, 404);
    assert_eq!(computer.calls(), 0);

    assert_eq!(computer.decide("ana", &question, "once").await, 204);
    assert_eq!(answer.next("approved").await, json!({"call": "c0"}));
    let result = answer.next("tool_result").await;
    assert_eq!(result["output"], "draw ran");
    answer.next("done").await;
    assert_eq!(
        computer.mock.lock().calls,
        [("draw".to_owned(), json!({"n": 1}))]
    );
    assert_eq!(
        computer.decide("ana", &question, "once").await,
        404,
        "twice"
    );
    computer.asks().await;
}

#[tokio::test]
async fn the_model_learns_that_the_user_does_not_want_it() {
    let computer = Computer::new().await;
    computer.asks().await;
    let output = computer.setup.asked(1).to_string();
    assert!(output.contains("the user did not allow it"), "{output}");
}

#[tokio::test]
async fn always_means_the_tool_as_it_is() {
    let computer = Computer::new().await;
    let mut answer = computer.begin().await;
    let question = answer.next("approval").await;
    assert_eq!(computer.decide("ana", &question, "always").await, 204);
    answer.next("done").await;
    computer.runs_at_once().await;

    computer.mock.lock().changed = ", and more";
    computer
        .until(|tool| tool.is_some_and(|tool| tool.contains("more")))
        .await;
    computer.asks().await;
    computer.mock.lock().changed = "";
    computer
        .until(|tool| tool.is_some_and(|tool| !tool.contains("more")))
        .await;
    computer.runs_at_once().await;

    let db = &computer.setup.app.app.db;
    let id = db.computers(computer.setup.user).await.unwrap()[0].id;
    let allowed = db.allowed_tools(id).await.unwrap();
    assert_eq!(allowed, [DRAW]);
    let path = format!("/api/computers/{id}/allowed");
    assert_eq!(computer.put("ben", "DELETE", &path, Value::Null).await, 204);
    computer.runs_at_once().await;
    assert_eq!(computer.put("ana", "DELETE", &path, Value::Null).await, 204);
    computer.asks().await;
}

#[tokio::test]
async fn yolo_mode_does_not_ask() {
    let computer = Computer::new().await;
    let mut answer = computer.begin().await;
    answer.next("approval").await;
    // Also answers what is open.
    computer.yolo(true).await;
    assert_eq!(answer.next("tool_result").await["output"], "draw ran");
    answer.next("done").await;
    computer.runs_at_once().await;
    computer.yolo(false).await;
    computer.asks().await;
}

#[tokio::test]
async fn nothing_runs_after_the_user_has_left() {
    let computer = Computer::new().await;
    let mut answer = computer.begin().await;
    let question = answer.next("approval").await;
    drop(answer);
    computer.setup.settled().await;
    assert_eq!(computer.decide("ana", &question, "once").await, 404);
    assert_eq!(computer.calls(), 0);
    let items = computer.setup.items().await;
    let output = items.last().unwrap()["output"].as_str().unwrap();
    assert_eq!(output, "The user cancelled this call.");
}

#[tokio::test]
async fn a_tool_that_is_switched_off_is_not_even_asked_about() {
    let computer = Computer::new().await;
    let off = ["pc-blender".to_owned()];
    computer
        .setup
        .change(Change {
            tools_off: Some(&off),
            ..Change::default()
        })
        .await;
    let mut answer = computer.begin().await;
    let result = answer.next("tool_result").await;
    assert_eq!(result["is_error"], true);
    assert_eq!(computer.calls(), 0);
}
