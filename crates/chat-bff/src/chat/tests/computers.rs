//! The tools on the computers of users ask before they run.

use tokio::task::JoinHandle;

use super::*;

const DRAW: &str = "pc-blender__draw";

const CONTROL: &str = "pc-blender__picture";

struct Computer {
    setup: Setup,
    mock: McpMock,
    _open: JoinHandle<()>,
}

impl Computer {
    /// Ana has a computer with Blender.
    async fn new() -> Self {
        let mock = McpMock::start(&["draw"]).await;
        Self::with(Format::Responses, mock).await
    }

    /// Its desktop can be controlled, and the model sees pictures.
    async fn desktop(format: Format) -> Self {
        let mock = McpMock::start(&["picture", "sleep"]).await;
        mock.lock().is_desktop = true;
        let computer = Self::with(format, mock).await;
        computer.see(&["text", "image"]);
        computer
    }

    /// What the model takes.
    fn see(&self, kinds: &[&str]) {
        if let Some(models) = &mut self.setup.llama_lb.lock().models {
            models["data"][1]["input_modalities"] = json!(kinds);
        }
    }

    async fn with(format: Format, mock: McpMock) -> Self {
        let setup = Setup::with(format, NONE, |config| {
            config.computers.enabled = true;
        })
        .await;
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
        Answer::new(response)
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

/// The pictures that the model saw in the results of its calls, and the results.
fn screens(asked: &Value) -> (usize, Vec<Value>) {
    let items = asked.as_array().unwrap().iter();
    let results: Vec<_> = items
        .filter(|item| item["type"] == "function_call_output" || item["role"] == "tool")
        .map(|item| {
            item.get("output")
                .unwrap_or_else(|| &item["content"])
                .clone()
        })
        .collect();
    let seen = results.iter().filter(|result| result.is_array()).count();
    (seen, results)
}

#[tokio::test]
async fn the_model_sees_the_desktop_that_it_controls() {
    let url = "data:image/png;base64,QUJD";
    for (format, expected) in [
        (
            Format::Responses,
            json!([
                {"type": "input_text", "text": "Drawn."},
                {"type": "input_image", "image_url": url, "detail": "auto"},
            ]),
        ),
        (
            Format::Completions,
            json!([
                {"type": "text", "text": "Drawn."},
                {"type": "image_url", "image_url": {"url": url}},
            ]),
        ),
    ] {
        let computer = Computer::desktop(format).await;
        let setup = &computer.setup;
        for _ in 0..7 {
            setup.reply(called(format, &[(CONTROL, "{}")]));
        }
        setup.reply(said(format, "Done."));
        let response = setup.post("ana", &json!({"text": "Go"})).await;
        let mut answer = Answer::new(response);
        // One question for the whole answer.
        let question = answer.next("approval").await;
        assert_eq!(question["whole_answer"], true);
        assert_eq!(computer.decide("ana", &question, "once").await, 204);
        let result = answer.next("tool_result").await;
        assert_eq!(result["files"].as_array().unwrap().len(), 1);
        answer.next("done").await;
        assert_eq!(computer.calls(), 7);
        assert_eq!(computer.mock.lock().ended, 1);

        assert_eq!(screens(&setup.asked(1)), (1, vec![expected]));
        // Old ones go three at a time.
        let seen: Vec<_> = (1..8).map(|at| screens(&setup.asked(at)).0).collect();
        assert_eq!(seen, [1, 2, 3, 4, 5, 3, 4]);
        let (_, results) = screens(&setup.asked(7));
        let old = results[0].as_str().unwrap();
        assert!(old.starts_with("Drawn.\n[You cannot see"), "{old}");

        // The next answer asks again.
        setup.reply(called(format, &[(CONTROL, "{}")]));
        setup.reply(said(format, "Done."));
        let response = setup.post("ana", &json!({"text": "Go"})).await;
        let mut answer = Answer::new(response);
        let question = answer.next("approval").await;
        assert_eq!(computer.decide("ana", &question, "deny").await, 204);
        answer.next("done").await;
        assert_eq!(computer.calls(), 7);
    }
}

#[tokio::test]
async fn pictures_of_other_tools_stay_with_the_user() {
    let mock = McpMock::start(&["picture"]).await;
    let computer = Computer::with(Format::Responses, mock).await;
    computer.see(&["text", "image"]);
    computer.yolo(true).await;
    let setup = &computer.setup;
    setup.reply(called(Format::Responses, &[(CONTROL, "{}")]));
    setup.reply(said(Format::Responses, "Done."));
    setup.say("Go").await;
    let (seen, results) = screens(&setup.asked(1));
    assert_eq!(seen, 0);
    assert!(results[0].as_str().unwrap().contains("You cannot see it"));
    assert_eq!(computer.mock.lock().ended, 0);
}

#[tokio::test]
async fn a_model_without_eyes_cannot_control_a_desktop() {
    let computer = Computer::desktop(Format::Responses).await;
    computer.see(&["text"]);
    computer.yolo(true).await;
    let setup = &computer.setup;
    setup.reply(called(Format::Responses, &[(CONTROL, "{}")]));
    setup.reply(said(Format::Responses, "Done."));
    setup.say("Go").await;
    let body = setup.llama_lb.lock().asked[0].body.clone();
    assert!(!body["tools"].to_string().contains("pc-blender"), "{body}");
    assert_eq!(computer.calls(), 0);
}

#[tokio::test]
async fn controlling_a_desktop_takes_more_steps() {
    let computer = Computer::desktop(Format::Responses).await;
    computer.yolo(true).await;
    let setup = &computer.setup;
    for _ in 0..MAX_STEPS {
        setup.reply(called(Format::Responses, &[(CONTROL, "{}")]));
    }
    let events = setup.say("Go").await;
    let last = ("error".to_owned(), json!({"error": "too-many-steps"}));
    assert_eq!(events.last(), Some(&last));
    assert_eq!(computer.calls(), MAX_STEPS);
    assert_eq!(computer.mock.lock().ended, 1, "also after an error");
}

#[tokio::test]
async fn a_desktop_hears_that_the_user_has_left() {
    let computer = Computer::desktop(Format::Responses).await;
    computer.yolo(true).await;
    let setup = &computer.setup;
    setup.reply(called(Format::Responses, &[("pc-blender__sleep", "{}")]));
    let response = setup.post("ana", &json!({"text": "Go"})).await;
    let mut answer = Answer::new(response);
    answer.next("tool_call").await;
    let ended = async {
        while computer.calls() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        drop(answer);
        while computer.mock.lock().ended == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(5), ended).await.unwrap();
}
