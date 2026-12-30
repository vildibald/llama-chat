use std::time::Duration;

use axum::http::StatusCode;
use reqwest::{
    Client,
    multipart::{Form, Part},
};
use serde_json::Value;
use tokio::time::timeout;

use super::*;
use crate::{
    db::now_ms,
    keys,
    sse::{Splitter, data},
    testing::{self, LlamaLbMock, Made, TOKEN, TestApp},
};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nmine";
const MASK: &[u8] = b"\x89PNG\r\n\x1a\nmask";
const LIMIT: Duration = Duration::from_secs(5);

struct Setup {
    llama_lb: LlamaLbMock,
    _app: TestApp,
    url: String,
    http: Client,
}

impl Setup {
    /// The user ben has no API key.
    async fn new() -> Self {
        let llama_lb = LlamaLbMock::start().await;
        let app = testing::app(|config| config.llama_lb.url.clone_from(&llama_lb.url)).await;
        let db = &app.app.db;
        let mut user = 0;
        for (id, name) in [(2, "ben"), (1, "ana")] {
            user = db.ensure_user(id, name).await.unwrap();
            db.add_session(name, user, now_ms() + 60_000).await.unwrap();
        }
        let token = Secret::new(TOKEN.to_owned());
        keys::provision(&app.app, &token, user).await.unwrap();
        let model = |id: &str, capabilities: Value| {
            json!({"id": id, "input_modalities": ["text", "image"],
                "output_modalities": ["image"], "capabilities": capabilities})
        };
        llama_lb.lock().models = Some(json!({"data": [
            {"id": "m"},
            model("painter", json!({"image_generation": true, "image_edit": true})),
            model("masker", json!({"image_edit": true, "mask": true})),
        ]}));
        let url = testing::start(&app).await;
        Self {
            llama_lb,
            _app: app,
            url,
            http: Client::new(),
        }
    }

    fn answer(&self, status: StatusCode, body: Value) {
        self.llama_lb.lock().media.pictures = Some((status, body));
    }

    fn made(&self) -> Vec<Made> {
        std::mem::take(&mut self.llama_lb.lock().media.made)
    }

    async fn send(
        &self,
        who: &str,
        order: &Value,
        files: &[(&'static str, &[u8])],
    ) -> reqwest::Response {
        let mut form = Form::new().text("order", order.to_string());
        for (name, content) in files {
            let part = Part::bytes(content.to_vec()).file_name("a.png");
            form = form.part(*name, part);
        }
        let url = format!("{}/api/pictures/generate", self.url);
        let request = self.http.post(url).multipart(form);
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat");
        request.send().await.unwrap()
    }

    /// The events of an answer.
    async fn events(&self, order: &Value, files: &[(&'static str, &[u8])]) -> Vec<(String, Value)> {
        let response = self.send("ana", order, files).await;
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["x-accel-buffering"], "no");
        let text = timeout(LIMIT, response.text()).await.unwrap().unwrap();
        let events = Splitter::default().push(text.as_bytes()).into_iter();
        let events = events.filter_map(|event| {
            let data = serde_json::from_str(&data(&event)?).unwrap();
            let text = String::from_utf8(event).unwrap();
            let name = text.lines().find_map(|line| line.strip_prefix("event: "));
            Some((name.unwrap().to_owned(), data))
        });
        events.collect()
    }

    async fn refusal(&self, order: &Value, files: &[(&'static str, &[u8])]) -> (u16, Value) {
        let response = self.send("ana", order, files).await;
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap();
        (status, body["error"].clone())
    }
}

fn picture(content: &[u8]) -> Value {
    json!({"data": [{"b64_json": STANDARD.encode(content)}]})
}

#[tokio::test]
async fn makes_and_changes_pictures() {
    let setup = Setup::new().await;
    // Longer than a part.
    let long: Vec<u8> = PNG.iter().copied().cycle().take(250_000).collect();
    setup.answer(StatusCode::OK, picture(&long));

    let order = json!({"model": "painter", "prompt": " A fox ", "size": "1024x1024"});
    let events = setup.events(&order, &[]).await;
    let (last, parts) = events.split_last().unwrap();
    assert_eq!(*last, ("picture".into(), json!({"mime": "image/png"})));
    assert_eq!(parts.len(), 3);
    let joined: String = parts
        .iter()
        .map(|(_, part)| part["content"].as_str().unwrap())
        .collect();
    assert_eq!(STANDARD.decode(joined).unwrap(), long);
    let made = setup.made();
    assert_eq!(made[0].path, "/v1/images/generations");
    assert_eq!(
        made[0].fields,
        json!({"model": "painter", "prompt": "A fox", "size": "1024x1024"})
    );

    let both: &[(&str, &[u8])] = &[("picture", PNG), ("mask", MASK)];
    for (model, expected) in [("masker", &["image", "mask"][..]), ("painter", &["image"])] {
        let order = json!({"model": model, "prompt": "Blue"});
        setup.events(&order, both).await;
        let made = &setup.made()[0];
        assert_eq!(made.path, "/v1/images/edits");
        let names: Vec<_> = made.files.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(names, expected);
        assert_eq!(made.files[0].2, PNG);
        assert!(expected.len() == 1 || made.files[1].2 == MASK);
    }

    // Upscalers need no text.
    let events = setup.events(&json!({"model": "masker"}), &both[..1]).await;
    assert_eq!(events.last().unwrap().0, "picture");
    assert_eq!(setup.made()[0].fields, json!({"model": "masker"}));
}

#[tokio::test]
async fn refuses_what_makes_no_sense() {
    let setup = Setup::new().await;
    let fox = json!({"model": "painter", "prompt": "A fox"});
    for (order, files, expected) in [
        (json!({"model": "painter"}), &[][..], (400, "bad-request")),
        (
            json!({"model": "painter", "prompt": "A", "size": "big"}),
            &[],
            (400, "bad-request"),
        ),
        (fox.clone(), &[("mask", MASK)], (400, "bad-request")),
        (fox.clone(), &[("other", PNG)], (400, "bad-request")),
        (fox, &[("picture", b"text")], (415, "not-a-picture")),
        // It can only change pictures.
        (
            json!({"model": "masker", "prompt": "A"}),
            &[],
            (404, "model-not-found"),
        ),
        (
            json!({"model": "m", "prompt": "A"}),
            &[("picture", PNG)],
            (404, "model-not-found"),
        ),
    ] {
        let (status, code) = setup.refusal(&order, files).await;
        assert_eq!((status, code.as_str().unwrap()), expected, "{order}");
    }
    assert_eq!(setup.made().len(), 0);
    let order = json!({"model": "painter", "prompt": "A fox"});
    assert_eq!(setup.send("ben", &order, &[]).await.status(), 401);
    assert_eq!(setup.send("eve", &order, &[]).await.status(), 401);
}

#[tokio::test]
async fn tells_why_there_is_no_picture() {
    let setup = Setup::new().await;
    let order = json!({"model": "painter", "prompt": "A fox"});
    for (status, body, expected) in [
        (
            StatusCode::BAD_REQUEST,
            json!({"error": {"message": "out of memory"}}),
            json!({"error": "model-failed", "message": "out of memory"}),
        ),
        (
            StatusCode::OK,
            json!({"data": []}),
            json!({"error": "model-failed"}),
        ),
        (
            StatusCode::TOO_MANY_REQUESTS,
            json!({}),
            json!({"error": "model-busy"}),
        ),
    ] {
        setup.answer(status, body);
        let events = setup.events(&order, &[]).await;
        assert_eq!(events, [("error".to_owned(), expected)]);
    }
}

#[tokio::test]
async fn closing_the_connection_cancels_the_work() {
    let setup = Setup::new().await;
    let order = json!({"model": "painter", "prompt": "A fox"});
    let response = setup.send("ana", &order, &[]).await;
    let begun = async {
        while setup.llama_lb.lock().media.made.is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(LIMIT, begun).await.unwrap();
    drop(response);
    let left = timeout(LIMIT, setup.llama_lb.left.notified()).await;
    left.expect("the request goes on");
}
