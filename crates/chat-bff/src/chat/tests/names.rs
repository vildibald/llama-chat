use base64::{Engine as _, engine::general_purpose::STANDARD};

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfox";

impl Setup {
    /// Asks for a name. The status, and the name or the code of the error.
    async fn find_name(&self, who: &str, path: &str, body: &Value) -> (u16, String) {
        let request = self.http.post(format!("{}/api/{path}/name", self.url));
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat");
        let response = request.json(body).send().await.unwrap();
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap();
        let found = ["title", "name", "error"].map(|field| body[field].as_str());
        (status, found.into_iter().flatten().next().unwrap().into())
    }

    async fn find_title(&self) -> String {
        let path = format!("conversations/{}", self.chat);
        let (status, title) = self.find_name("ana", &path, &Value::Null).await;
        assert_eq!(status, 200, "{title}");
        title
    }
}

#[tokio::test]
async fn the_model_finds_a_title() {
    for format in FORMATS {
        let setup = Setup::new(format).await;
        // Nothing was said yet.
        assert_eq!(setup.find_title().await, "");
        setup.reply(said(format, "Foxes are clever."));
        setup.say("Tell me about\nfoxes").await;
        setup.reply(said(format, "\"Clever foxes.\"\n"));
        assert_eq!(setup.find_title().await, "Clever foxes");
        let asked = setup.asked(1);
        assert_eq!(asked.as_array().unwrap().len(), 2);
        assert_eq!(asked[0]["role"], "system");
        assert!(asked[0].to_string().contains("safe for work"), "{asked}");
        let content = asked[1].to_string();
        assert!(content.contains("User: Tell me about\\nfoxes"), "{asked}");
        assert!(content.contains("Assistant: Foxes are clever."), "{asked}");
        assert_eq!(setup.llama_lb.lock().asked[1].body.get("tools"), None);
        assert_eq!(setup.items().await.len(), 3, "it is not part of the chat");

        // It has one now.
        assert_eq!(setup.find_title().await, "Clever foxes");
        assert_eq!(setup.llama_lb.lock().asked.len(), 2);
    }
}

#[tokio::test]
async fn a_title_of_the_user_stays() {
    let format = Format::Completions;
    let setup = Setup::new(format).await;
    setup.reply(said(format, "Hello."));
    setup.say("Hi").await;
    let change = Change {
        title: Some("Mine"),
        ..Change::default()
    };
    setup.change(change).await;
    assert_eq!(setup.find_title().await, "Mine");
    assert_eq!(setup.llama_lb.lock().asked.len(), 1);
    // Also if it comes while the model still thinks.
    let db = &setup.app.app.db;
    let replaced = db.replace_title(setup.user, &setup.chat, "Hi", "Greeting");
    replaced.await.unwrap();
    assert_eq!(setup.find_title().await, "Mine");
}

#[tokio::test]
async fn without_a_good_answer_the_title_stays() {
    let format = Format::Completions;
    let setup = Setup::new(format).await;
    setup.reply(said(format, "Hello."));
    setup.say("Hi").await;
    setup.reply(said(format, " "));
    assert_eq!(setup.find_title().await, "Hi");
    setup.reply(said(format, &"I would like to help. ".repeat(9)));
    assert_eq!(setup.find_title().await, "Hi");
    // It broke off.
    setup.reply(partly(format, "Greet"));
    assert_eq!(setup.find_title().await, "Hi");
    setup.reply_with(StatusCode::TOO_MANY_REQUESTS, String::new(), Then::End);
    assert_eq!(setup.find_title().await, "Hi");
    setup.reply(said(format, "Greeting"));
    assert_eq!(setup.find_title().await, "Greeting");

    let path = format!("conversations/{}", setup.chat);
    let other = setup.find_name("ben", &path, &Value::Null).await;
    assert_eq!(other, (404, "not-found".into()));
}

#[tokio::test]
async fn a_model_names_a_picture() {
    for format in FORMATS {
        let setup = media::setup(format).await;
        let db = &setup.app.app.db;
        let added = db.add_picture(setup.user, "IMG_1", PNG).await.unwrap();
        let path = format!("pictures/{}", added.id);
        let preview = STANDARD.encode(PNG);

        setup.reply(said(format, "Red fox"));
        let body = json!({"model": "m", "preview": preview});
        let named = setup.find_name("ana", &path, &body).await;
        assert_eq!(named, (200, "Red fox".into()));
        let asked = setup.asked(0).to_string();
        assert!(asked.contains("safe for work"), "{asked}");
        assert!(asked.contains(&format!("data:image/png;base64,{preview}")));

        setup.reply(said(format, "Blue fox"));
        let body = json!({"model": "blind", "description": "A fox, but blue"});
        let named = setup.find_name("ana", &path, &body).await;
        assert_eq!(named, (200, "Blue fox".into()));
        assert!(setup.asked(1).to_string().contains("A fox, but blue"));

        for (who, body, expected) in [
            ("ana", json!({"model": "m"}), (400, "bad-request")),
            (
                "ana",
                json!({"model": "m", "description": " "}),
                (400, "bad-request"),
            ),
            (
                "ana",
                json!({"model": "m", "preview": "Zm94"}),
                (415, "not-a-picture"),
            ),
            (
                "ana",
                json!({"model": "blind", "preview": preview}),
                (404, "model-not-found"),
            ),
            (
                "ana",
                json!({"model": "painter", "description": "A fox"}),
                (404, "model-not-found"),
            ),
            (
                "ben",
                json!({"model": "m", "description": "A fox"}),
                (404, "not-found"),
            ),
        ] {
            let (status, error) = setup.find_name(who, &path, &body).await;
            assert_eq!((status, error.as_str()), expected, "{body}");
        }
        assert_eq!(setup.llama_lb.lock().asked.len(), 2);

        db.replace_name(setup.user, &added.id, "IMG_1", "Late")
            .await
            .unwrap();
        let picture = db.picture(setup.user, &added.id).await.unwrap();
        assert_eq!(picture.unwrap().name, "Blue fox");
    }
}
