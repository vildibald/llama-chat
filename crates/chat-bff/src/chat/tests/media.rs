//! Pictures and videos in conversations.

use axum::http::StatusCode;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::multipart::{Form, Part};

use super::*;
use crate::{
    db::{Models, Preferred},
    media::{
        jobs,
        tools::{self, Choices},
    },
    testing::Made,
};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nmine";
const MADE: &[u8] = b"\x89PNG\r\n\x1a\nmade";
const MP4: &[u8] = b"\0\0\0\x18ftypisom and so on";

/// `m` can see pictures, `blind` cannot.
pub async fn setup(format: Format) -> Setup {
    setup_with(format, |_| {}).await
}

async fn setup_with(format: Format, edit: impl FnOnce(&mut Config)) -> Setup {
    let setup = Setup::with(format, NONE, edit).await;
    let api = match format {
        Format::Responses => json!(["responses"]),
        Format::Completions => json!(["openai"]),
    };
    let model = |id: &str, input: Value, output: &str, capabilities: Value| {
        json!({"id": id, "api": api, "input_modalities": input, "output_modalities": [output],
            "capabilities": capabilities})
    };
    let both = json!(["text", "image"]);
    let mut lb = setup.llama_lb.lock();
    lb.models = Some(json!({"data": [
        model("m", both.clone(), "text", Value::Null),
        model("blind", json!(["text"]), "text", Value::Null),
        model("painter", both.clone(), "image", json!({"image_generation": true, "image_edit": true})),
        model("upscaler", both.clone(), "image", json!({"image_edit": true})),
        model("filmer", both, "video", json!({"video_generation": true})),
    ]}));
    lb.media.pictures = Some(pictures(1));
    lb.media.file = Some((StatusCode::OK, MP4.to_vec()));
    drop(lb);
    setup
}

fn pictures(count: usize) -> (StatusCode, Value) {
    let picture = json!({"b64_json": STANDARD.encode(MADE)});
    (StatusCode::OK, json!({"data": vec![picture; count]}))
}

fn state(state: Value) -> (StatusCode, Value) {
    (StatusCode::OK, state)
}

impl Setup {
    /// Sends a message with files.
    async fn upload(&self, message: &Value, files: &[&[u8]]) -> reqwest::Response {
        let mut form = Form::new().text("message", message.to_string());
        for file in files {
            let part = Part::bytes(file.to_vec()).file_name("C:\\me/my cat.JPG");
            form = form.part("file", part.mime_str("text/html").unwrap());
        }
        let url = format!("{}/api/conversations/{}/messages", self.url, self.chat);
        let request = self.http.post(url).multipart(form);
        let request = request
            .header("cookie", "llama_chat_session=ana")
            .header("x-requested-with", "llama-chat");
        request.send().await.unwrap()
    }

    async fn upload_ok(&self, message: Value, files: &[&[u8]]) -> Events {
        let response = self.upload(&message, files).await;
        assert_eq!(response.status(), 200);
        parse(&response.text().await.unwrap())
    }

    fn made(&self) -> Vec<Made> {
        self.llama_lb.lock().media.made.clone()
    }

    async fn video(&self, who: &str, id: &str) -> (u16, Value) {
        let response = self.get(who, &format!("/api/videos/{id}")).await;
        (response.status().as_u16(), response.json().await.unwrap())
    }

    /// Waits until a video has this status.
    async fn video_until(&self, id: &str, status: &str) -> Value {
        let reached = async {
            loop {
                let (_, video) = self.video("ana", id).await;
                if video["status"] == status {
                    return video;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let reached = timeout(Duration::from_secs(5), reached).await;
        reached.unwrap_or_else(|_| panic!("the video is never {status}"))
    }

    async fn until_cancelled(&self) {
        let cancelled = async {
            while self.llama_lb.lock().media.cancelled.is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let cancelled = timeout(Duration::from_secs(5), cancelled).await;
        cancelled.expect("the video is not cancelled");
        assert_eq!(self.llama_lb.lock().media.cancelled, ["video_1"]);
    }

    /// Starts a video by the switch and returns its id.
    async fn film(&self) -> String {
        let order = json!({"kind": "video", "model": "filmer", "seconds": 5});
        let events = self.send(json!({"text": "Waves", "media": order})).await;
        assert_eq!(names(&events), ["media", "done"]);
        events[0].1["videos"][0].as_str().unwrap().to_owned()
    }
}

fn id_of(files: &Value, at: usize) -> String {
    files["files"][at]["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn the_switch_sends_the_text_to_an_image_model() {
    for format in FORMATS {
        let setup = setup(format).await;
        setup.llama_lb.lock().media.pictures = Some(pictures(1));
        let order = json!({"kind": "image", "model": "painter", "size": "1024x768", "n": 2});
        let events = setup.send(json!({"text": " A cat ", "media": order})).await;
        assert_eq!(names(&events), ["media", "done"]);
        assert_eq!(events[1].1["conversation"]["title"], "A cat");
        let expected = Made {
            path: "/v1/images/generations".into(),
            fields: json!({"model": "painter", "prompt": "A cat", "size": "1024x768"}),
            files: vec![],
        };
        // Many engines refuse to make several at once.
        let twice = [expected.clone(), expected];
        assert_eq!(setup.made(), twice);
        let old = id_of(&events[0].1, 1);
        let shown = setup.file("ana", &old).await;
        assert_eq!(shown.headers()["content-type"], "image/png");
        assert_eq!(shown.bytes().await.unwrap(), MADE);

        // Once more, with the same model and options.
        let events = setup.send(json!({"again": true})).await;
        assert_eq!(setup.made(), [twice.clone(), twice].concat());
        assert_eq!(setup.file("ana", &old).await.status(), 404);
        assert_eq!(setup.items().await.len(), 2);

        // The chat model gets to know about it, but nothing for the page.
        setup.reply(said(format, "Nice."));
        let last = setup.say("Do you like it?").await;
        assert_eq!(last.last().unwrap().0, "done");
        let asked = setup.asked(0);
        assert_eq!(asked.as_array().unwrap().len(), 3);
        let note = "[The model painter made picture 1, picture 2 for this message.]";
        assert!(asked[1].to_string().contains(note), "{asked}");
        assert_eq!(asked[1]["role"], "assistant");
        assert!(!asked.to_string().contains("llama_chat"), "{asked}");
        assert_eq!(
            setup.file("ana", &id_of(&events[0].1, 0)).await.status(),
            200
        );
    }
}

#[tokio::test]
async fn pictures_can_be_sent_and_used_again() {
    let setup = setup(Format::Completions).await;
    let order = json!({"kind": "image", "model": "upscaler"});
    let message = json!({"media": order});
    let events = setup.upload_ok(message, &[PNG]).await;
    assert_eq!(names(&events), ["question", "media", "done"]);
    // Name and type follow from the content.
    let file = &events[0].1["files"][0];
    assert_eq!(
        (&file["name"], &file["mime"]),
        (&json!("my cat.png"), &json!("image/png"))
    );
    assert_eq!(events[2].1["conversation"]["title"], "Picture");
    let sent = |name: &str, content: &[u8]| (name.into(), "image/png".into(), content.to_vec());
    let first = Made {
        path: "/v1/images/edits".into(),
        fields: json!({"model": "upscaler"}),
        files: vec![sent("image", PNG)],
    };
    assert_eq!(setup.made(), std::slice::from_ref(&first));

    // The picture of the user stays when the answer is replaced.
    let mine = id_of(&events[0].1, 0);
    let events = setup.send(json!({"again": true})).await;
    assert_eq!(setup.made(), [first.clone(), first]);
    assert_eq!(setup.file("ana", &mine).await.bytes().await.unwrap(), PNG);

    let made = id_of(&events[0].1, 0);
    let order = json!({"kind": "image", "model": "painter"});
    let message = json!({"text": "Mix", "media": order, "pictures": [made, mine]});
    setup.upload_ok(message, &[PNG]).await;
    let last = setup.made().pop().unwrap();
    assert_eq!(last.fields, json!({"model": "painter", "prompt": "Mix"}));
    let names = ["image[]"; 3];
    let contents = [MADE, PNG, PNG];
    let expected: Vec<_> = names
        .iter()
        .zip(contents)
        .map(|(n, c)| sent(n, c))
        .collect();
    assert_eq!(last.files, expected);
}

#[tokio::test]
async fn a_chat_model_sees_attached_pictures() {
    for format in FORMATS {
        let setup = setup(format).await;
        setup.reply(said(format, "A cat."));
        let events = setup
            .upload_ok(json!({"text": "What is it?"}), &[PNG, PNG])
            .await;
        assert_eq!(events[0].0, "question");
        assert_eq!(events.last().unwrap().0, "done");
        let url = format!("data:image/png;base64,{}", STANDARD.encode(PNG));
        let text = "What is it?\n\n[The user has attached picture 1.]\n\
                    [The user has attached picture 2.]";
        let content = match format {
            Format::Responses => {
                let picture = json!({"type": "input_image", "image_url": url, "detail": "auto"});
                json!([{"type": "input_text", "text": text}, picture, picture])
            }
            Format::Completions => {
                let picture = json!({"type": "image_url", "image_url": {"url": url}});
                json!([{"type": "text", "text": text}, picture, picture])
            }
        };
        assert_eq!(setup.asked(0)[0]["content"], content);

        let blind = Change {
            model: Some("blind"),
            ..Change::default()
        };
        setup.change(blind).await;
        setup.reply(said(format, "I do not know."));
        setup.say("Sure?").await;
        let asked = setup.asked(1).to_string();
        assert!(
            asked.contains("attached picture 2. You cannot see it."),
            "{asked}"
        );
        assert!(!asked.contains("base64"), "{asked}");
    }
}

#[tokio::test]
async fn pictures_of_messages_without_an_answer_are_not_lost() {
    for format in FORMATS {
        let setup = setup(format).await;
        for _ in 0..2 {
            setup.reply_with(StatusCode::BAD_GATEWAY, String::new(), Then::End);
        }
        setup.reply(said(format, "Two."));
        setup.upload_ok(json!({"text": "One"}), &[PNG]).await;
        setup.upload_ok(json!({"text": "Two"}), &[MADE]).await;
        setup.say("How many?").await;
        let asked = setup.asked(2);
        assert_eq!(asked.as_array().unwrap().len(), 1);
        let asked = asked.to_string();
        assert_eq!(asked.matches("data:image/png").count(), 2, "{asked}");
        assert!(asked.contains("picture 2.]\\n\\nHow many?"), "{asked}");
    }
}

#[tokio::test]
async fn only_the_newest_pictures_are_sent() {
    let format = Format::Responses;
    let setup = setup(format).await;
    for _ in 0..3 {
        setup.reply(said(format, "Ok."));
        setup.upload_ok(json!({"text": "Look"}), &[PNG; 4]).await;
    }
    let asked = setup.asked(2).to_string();
    assert_eq!(asked.matches("data:image/png").count(), 10);
    for number in 1..=12 {
        let hidden = format!("picture {number}. You cannot see it.");
        assert_eq!(
            asked.contains(&hidden),
            [3, 4].contains(&number),
            "{number}"
        );
    }
}

#[tokio::test]
async fn wrong_messages_change_nothing() {
    let setup = setup(Format::Responses).await;
    let image = json!({"kind": "image", "model": "painter"});
    for (message, files, expected) in [
        (
            json!({"text": "a"}),
            &[&b"\0svg"[..]][..],
            (415, "unreadable-file"),
        ),
        (json!({"text": "a"}), &[PNG; 5], (400, "bad-request")),
        (json!({"again": true}), &[PNG], (400, "bad-request")),
        (json!({"nope": true}), &[PNG], (400, "bad-request")),
        (
            json!({"text": "a", "pictures": ["x"]}),
            &[],
            (400, "bad-request"),
        ),
        (
            json!({"text": " ", "media": image}),
            &[],
            (400, "bad-request"),
        ),
        (
            json!({"text": "a", "media": {"kind": "video", "model": "painter"}}),
            &[],
            (404, "model-not-found"),
        ),
        (
            json!({"text": "a", "media": {"kind": "image", "model": "m"}}),
            &[],
            (404, "model-not-found"),
        ),
    ] {
        let response = setup.upload(&message, files).await;
        let status = response.status().as_u16();
        let body: Value = response.json().await.unwrap();
        assert_eq!(
            (status, body["error"].as_str().unwrap()),
            expected,
            "{message}"
        );
    }
    let mut large = PNG.to_vec();
    large.resize(MAX_UPLOAD + (2 << 20), 0);
    let response = setup.upload(&json!({"text": "a"}), &[&large]).await;
    assert_eq!(response.status(), 413);
    assert_eq!(setup.items().await, Vec::<Value>::new());
    assert_eq!(setup.made(), []);

    // A picture of someone else, or from another conversation.
    setup.reply(said(Format::Responses, "Ok."));
    let events = setup.upload_ok(json!({"text": "Look"}), &[PNG]).await;
    let id = id_of(&events[0].1, 0);
    assert_eq!(setup.file("ben", &id).await.status(), 404);
    let db = &setup.app.app.db;
    let other = db
        .add_conversation(setup.user, "", "m".into(), &[], &[])
        .await
        .unwrap();
    let url = format!("{}/api/conversations/{}/messages", setup.url, other.id);
    let request = setup
        .http
        .post(url)
        .json(&json!({"text": "a", "pictures": [id]}));
    let request = request
        .header("cookie", "llama_chat_session=ana")
        .header("x-requested-with", "llama-chat");
    assert_eq!(request.send().await.unwrap().status(), 400);
}

#[tokio::test]
async fn errors_of_a_media_model_can_be_tried_again() {
    let setup = setup(Format::Responses).await;
    let error = json!({"error": {"message": "size too large"}});
    let order = json!({"kind": "image", "model": "painter"});
    let ask = json!({"text": "A cat", "media": order});
    let empty = json!({"data": []});
    for (status, body, expected) in [
        (
            StatusCode::BAD_REQUEST,
            error,
            json!({"error": "model-failed", "message": "size too large"}),
        ),
        (
            StatusCode::TOO_MANY_REQUESTS,
            json!({}),
            json!({"error": "model-busy"}),
        ),
        (StatusCode::OK, empty, json!({"error": "model-failed"})),
    ] {
        setup.llama_lb.lock().media.pictures = Some((status, body));
        let is_first = setup.items().await.is_empty();
        let events = setup
            .send(if is_first { ask.clone() } else { json!({}) })
            .await;
        assert_eq!(events, [("error".to_owned(), expected)]);
        assert_eq!(setup.items().await.len(), 1);
    }
    setup.llama_lb.lock().media.pictures = Some(pictures(1));
    assert_eq!(names(&setup.send(json!({})).await), ["media", "done"]);
}

#[tokio::test]
async fn leaving_stops_the_image_model() {
    let setup = setup(Format::Responses).await;
    setup.llama_lb.lock().media.pictures = None;
    let order = json!({"kind": "image", "model": "painter"});
    let ask = json!({"text": "A cat", "media": order});
    let response = setup.post("ana", &ask).await;
    let begun = async {
        while setup.made().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    timeout(Duration::from_secs(5), begun).await.unwrap();
    drop(response);
    let left = timeout(Duration::from_secs(5), setup.llama_lb.left.notified()).await;
    left.expect("the request goes on");
    setup.settled().await;
    assert_eq!(setup.items().await.len(), 1);
}

#[tokio::test]
async fn a_chat_model_makes_and_edits_pictures() {
    for format in FORMATS {
        let setup = setup(format).await;
        let first = r#"{"prompt": "A cat", "format": "portrait"}"#;
        let edit = |n: u8, model: &str| {
            format!(r#"{{"pictures": [{n}], "prompt": "Darker", "model": "{model}"}}"#)
        };
        let (wrong, no_model, good) = (edit(3, "painter"), edit(2, "m"), edit(2, "painter"));
        setup.reply(called(format, &[("media__make_image", first)]));
        let edits = [&wrong, &no_model, &good].map(|input| ("media__edit_image", input.as_str()));
        setup.reply(called(format, &edits));
        setup.reply(said(format, "Here."));
        let events = setup.upload_ok(json!({"text": "Draw"}), &[PNG]).await;
        assert_eq!(events.last().unwrap().0, "done");
        let results = events.iter().filter(|(name, _)| name == "tool_result");
        let results: Vec<_> = results.map(|(_, data)| data).collect();
        let failed: Vec<_> = results.iter().map(|data| &data["is_error"]).collect();
        assert_eq!(failed, [false, true, true, false]);
        assert_eq!(results[0]["files"][0]["name"], "picture-1.png");
        assert_eq!(results[0].get("videos"), None);
        let output = |at: usize| results[at]["output"].as_str().unwrap();
        assert!(output(1).contains("There is no picture 3. This conversation has 2"));
        assert!(output(2).contains("one of these: painter, upscaler."));

        let made = setup.made();
        assert_eq!(made.len(), 2);
        let expected = json!({"model": "painter", "prompt": "A cat", "size": "832x1216"});
        assert_eq!(made[0].fields, expected);
        assert_eq!(
            made[1].fields,
            json!({"model": "painter", "prompt": "Darker"})
        );
        assert_eq!(made[1].files[0].2, MADE);
        // The model learns the number.
        let asked = setup.asked(1).to_string();
        assert!(asked.contains("is picture 2.]"), "{asked}");
    }
}

#[tokio::test]
async fn a_chat_model_chooses_formats_and_the_number_of_pictures() {
    let format = Format::Completions;
    let setup = setup(format).await;
    let make = "media__make_image";
    let edit = "media__edit_image";
    let film = "media__make_video";
    let calls = [
        (
            make,
            json!({"prompt": "A", "format": "large_square", "count": 3}),
        ),
        // Too many, and what is usual.
        (make, json!({"prompt": "B", "format": "square", "count": 9})),
        (make, json!({"prompt": "C", "count": 1})),
        (make, json!({"prompt": "D", "format": "round"})),
        (
            edit,
            json!({"pictures": [1], "prompt": "E", "model": "painter",
            "format": "landscape", "count": 2}),
        ),
        (
            edit,
            json!({"pictures": [1], "prompt": "F", "model": "painter",
            "format": "same", "count": 1}),
        ),
        (film, json!({"prompt": "G", "format": "large_portrait"})),
        (
            film,
            json!({"prompt": "H", "pictures": [], "format": "any", "seconds": 3}),
        ),
        (film, json!({"prompt": "I", "format": "square"})),
    ]
    .map(|(name, input)| (name, input.to_string()));
    let calls = calls
        .each_ref()
        .map(|(name, input)| (*name, input.as_str()));
    setup.reply(called(format, &calls));
    setup.reply(said(format, "Here."));
    let events = setup.upload_ok(json!({"text": "Go"}), &[PNG]).await;
    let results = events.iter().filter(|(name, _)| name == "tool_result");
    let failed: Vec<_> = results
        .filter(|(_, data)| data["is_error"] == true)
        .map(|(_, data)| data["output"].as_str().unwrap())
        .collect();
    assert_eq!(
        failed,
        [
            "Set format to one of these: square, landscape, portrait, large_square.",
            "Set format to one of these: any, landscape, portrait, large_landscape, large_portrait.",
        ]
    );
    let mut orders: Vec<_> = setup.made().into_iter().map(|made| made.fields).collect();
    orders.sort_by_key(|fields| fields["prompt"].to_string());
    // Several pictures are several requests.
    let orders: Vec<_> = orders
        .chunk_by(|a, b| a == b)
        .map(|same| {
            let mut order = same[0].clone();
            if same.len() > 1 {
                order["times"] = same.len().into();
            }
            order
        })
        .collect();
    assert_eq!(
        orders,
        [
            json!({"model": "painter", "prompt": "A", "size": "1536x1536", "times": 3}),
            json!({"model": "painter", "prompt": "B", "size": "1024x1024", "times": 4}),
            json!({"model": "painter", "prompt": "C", "size": "1024x1024"}),
            json!({"model": "painter", "prompt": "E", "size": "1216x832", "times": 2}),
            json!({"model": "painter", "prompt": "F"}),
            json!({"model": "filmer", "prompt": "G", "size": "720x1280"}),
            json!({"model": "filmer", "prompt": "H", "seconds": 3}),
        ]
    );
}

#[tokio::test]
async fn pictures_that_were_made_count_if_the_next_one_fails() {
    let format = Format::Responses;
    let setup = setup(format).await;
    setup.llama_lb.lock().media.pictures = Some(pictures(1));
    setup.llama_lb.lock().media.working = Some(2);
    let input = json!({"prompt": "A", "format": "square", "count": 4}).to_string();
    setup.reply(called(format, &[("media__make_image", &input)]));
    setup.reply(said(format, "Here."));
    let events = setup.say("Four cats").await;
    let (_, result) = events
        .iter()
        .find(|(name, _)| name == "tool_result")
        .unwrap();
    assert_eq!(result["is_error"], false);
    let output = result["output"].as_str().unwrap();
    assert!(output.starts_with("Only 2 of 4 pictures could be made."));
    let files = result["files"].as_array().unwrap();
    let names: Vec<_> = files.iter().map(|file| &file["name"]).collect();
    assert_eq!(names, ["picture-1.png", "picture-2.png"]);
    assert_eq!(setup.made().len(), 3);
}

#[tokio::test]
async fn the_built_in_tools_depend_on_the_models() {
    let setup = setup(Format::Responses).await;
    let list: Value = setup.get("ana", "/api/tools").await.json().await.unwrap();
    let names = |list: &Value| {
        let tools = list["servers"][0]["tools"].as_array().into_iter().flatten();
        tools
            .map(|tool| tool["title"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(list["servers"][0]["name"], "media");
    assert_eq!(names(&list), ["make_image", "edit_image", "make_video"]);
    setup.reply(said(Format::Responses, "Ok."));
    setup.say("Hi").await;
    let sent = setup.llama_lb.lock().asked[0].body["tools"].clone();
    // The model has to choose only where there is a choice.
    assert_eq!(sent[0]["parameters"]["properties"].get("model"), None);
    let choice = &sent[1]["parameters"]["properties"]["model"]["enum"];
    assert_eq!(*choice, json!(["painter", "upscaler"]));

    let off = ["media".to_owned()];
    let off = Change {
        tools_off: Some(&off),
        ..Change::default()
    };
    setup.change(off).await;
    setup.reply(said(Format::Responses, "Ok."));
    setup.say("Hi").await;
    assert_eq!(setup.llama_lb.lock().asked[1].body.get("tools"), None);

    let abilities: Value = setup.get("ana", "/api/models").await.json().await.unwrap();
    assert_eq!(abilities["data"][0]["can"], json!(["chat", "see"]));
    assert_eq!(abilities["data"][3]["can"], json!(["edit_image"]));
    assert_eq!(abilities["data"][3]["preferred"], json!([]));
    // The upscaler makes no new pictures.
    let models = Preferred {
        make_image: "upscaler".into(),
        edit_image: "upscaler".into(),
        make_video: "gone".into(),
    };
    let db = &setup.app.app.db;
    db.set_preferred_models(&models).await.unwrap();
    let list = setup.get("ana", "/api/models").await.text().await.unwrap();
    assert!(!list.contains("gone"), "{list}");
    let list: Value = serde_json::from_str(&list).unwrap();
    assert_eq!(list["data"][3]["preferred"], json!(["edit_image"]));
    assert_eq!(list["data"][2]["preferred"], json!([]));

    setup.llama_lb.lock().models = Some(json!({"data": [{"id": "m"}]}));
    let list: Value = setup.get("ana", "/api/tools").await.json().await.unwrap();
    assert_eq!(list["servers"].as_array().unwrap().len(), 1);
    assert_eq!(list["servers"][0]["name"], "files");
}

#[tokio::test]
async fn the_user_chooses_the_model_for_pictures() {
    for format in FORMATS {
        let setup = setup(format).await;
        let choose = async |name: &str| {
            let change = Change {
                image_model: Some(name),
                ..Change::default()
            };
            setup.change(change).await;
        };
        let offered = |at: usize| setup.llama_lb.lock().asked[at].body["tools"].to_string();
        let edit = |model: Value| {
            let mut input = json!({"pictures": [1], "prompt": "Blue"});
            if !model.is_null() {
                input["model"] = model;
            }
            called(format, &[("media__edit_image", &input.to_string())])
        };

        choose("upscaler").await;
        setup.reply(edit(Value::Null));
        setup.reply(said(format, "Here."));
        setup.upload_ok(json!({"text": "Go"}), &[PNG]).await;
        assert_eq!(setup.made().pop().unwrap().fields["model"], "upscaler");
        let tools = offered(0);
        assert!(
            tools.contains(r#""enum":["upscaler","painter"]"#),
            "{tools}"
        );
        assert!(tools.contains("has now chosen upscaler"), "{tools}");

        // The chat model can take another one, and the user gets to know it.
        setup.reply(edit(json!("painter")));
        setup.reply(said(format, "Here."));
        let events = setup.say("Go").await;
        assert_eq!(setup.made().pop().unwrap().fields["model"], "painter");
        let result = events.iter().find(|(name, _)| name == "tool_result");
        assert_eq!(result.unwrap().1["model"], "painter");
        let items = setup.items().await;
        let mut stored = items
            .iter()
            .filter_map(|item| item[EXTRA]["model"].as_str());
        assert!(stored.by_ref().eq(["upscaler", "painter"]));

        // Another one does what it cannot.
        let make = json!({"prompt": "A cat", "format": "square", "count": 1}).to_string();
        setup.reply(called(format, &[("media__make_image", &make)]));
        setup.reply(said(format, "Here."));
        setup.say("Go").await;
        assert_eq!(setup.made().pop().unwrap().fields["model"], "painter");

        // Without a choice, or if it is gone, the chat model chooses.
        for (name, wanted) in [("gone", "painter"), ("", "upscaler")] {
            choose(name).await;
            let asked = setup.llama_lb.lock().asked.len();
            setup.reply(edit(json!(wanted)));
            setup.reply(said(format, "Here."));
            setup.say("Go").await;
            assert_eq!(setup.made().pop().unwrap().fields["model"], wanted);
            let tools = offered(asked);
            assert!(
                tools.contains(r#""enum":["painter","upscaler"]"#),
                "{tools}"
            );
            assert!(!tools.contains("has now chosen"), "{tools}");
        }
    }
}

#[tokio::test]
async fn the_admin_prefers_a_model_for_pictures() {
    for format in FORMATS {
        let setup = setup(format).await;
        let edit = |model: Option<&str>| {
            let mut input = json!({"pictures": [1], "prompt": "Blue"});
            if let Some(model) = model {
                input["model"] = model.into();
            }
            called(format, &[("media__edit_image", &input.to_string())])
        };
        // Answers with one call. Returns what was offered, and the model that did the work.
        let work = async |call: String| {
            let asked = setup.llama_lb.lock().asked.len();
            setup.reply(call);
            setup.reply(said(format, "Here."));
            if asked == 0 {
                setup.upload_ok(json!({"text": "Go"}), &[PNG]).await;
            } else {
                setup.say("Go").await;
            }
            let tools = setup.llama_lb.lock().asked[asked].body["tools"].to_string();
            (tools, setup.made().pop().unwrap().fields["model"].clone())
        };
        let prefer = async |make: &str, edit: &str| {
            let models = Preferred {
                make_image: make.into(),
                edit_image: edit.into(),
                make_video: String::new(),
            };
            let db = &setup.app.app.db;
            db.set_preferred_models(&models).await.unwrap();
        };
        let choose = async |name: &str| {
            let change = Change {
                image_model: Some(name),
                ..Change::default()
            };
            setup.change(change).await;
        };

        prefer("", "upscaler").await;
        let (tools, model) = work(edit(None)).await;
        assert_eq!(model, "upscaler");
        let first = r#""enum":["upscaler","painter"]"#;
        assert!(tools.contains(first), "{tools}");
        assert!(tools.contains("Usually this is upscaler"), "{tools}");
        // The chat model can take another one.
        assert_eq!(work(edit(Some("painter"))).await.1, "painter");

        // So can the user.
        choose("painter").await;
        let (tools, model) = work(edit(None)).await;
        assert_eq!(model, "painter");
        assert!(tools.contains("has now chosen painter"), "{tools}");
        assert!(!tools.contains("Usually"), "{tools}");

        // One that is gone, and one for other work, do not count.
        choose("").await;
        for (make, edit_with) in [("", "gone"), ("upscaler", "")] {
            prefer(make, edit_with).await;
            let (tools, _) = work(edit(Some("painter"))).await;
            assert!(!tools.contains("Usually"), "{tools}");
        }
    }
}

#[test]
fn the_preferred_one_does_what_the_choice_of_the_user_cannot() {
    let model = |id: &str, can: Value| json!({"id": id, "output_modalities": ["image"], "capabilities": can});
    let models = json!({"data": [
        model("painter", json!({"image_generation": true, "image_edit": true})),
        model("sketcher", json!({"image_generation": true, "image_edit": true})),
        model("upscaler", json!({"image_edit": true})),
    ]});
    let preferred = Preferred {
        make_image: "sketcher".into(),
        edit_image: "sketcher".into(),
        ..Preferred::default()
    };
    let choices = Choices {
        user: Models {
            image: "upscaler",
            ..Models::default()
        },
        preferred: Some(&preferred),
    };
    let server = tools::server(&models, choices).unwrap();
    let first = |at: usize| server.tools[at].parameters["properties"]["model"]["enum"][0].clone();
    assert_eq!([first(0), first(1)], ["sketcher", "upscaler"]);
}

#[test]
fn a_choice_counts_only_for_its_kind() {
    let model = |id: &str, can: Value| {
        let kind = if can["video_generation"] == true {
            "video"
        } else {
            "image"
        };
        json!({"id": id, "output_modalities": [kind], "capabilities": can})
    };
    let models = json!({"data": [
        model("painter", json!({"image_generation": true})),
        model("sketcher", json!({"image_generation": true})),
        model("filmer", json!({"video_generation": true})),
        model("animator", json!({"video_generation": true})),
    ]});
    let offered = |image, video| {
        let chosen = Models {
            chat: "m",
            effort: "",
            image,
            video,
        };
        let choices = Choices {
            user: chosen,
            preferred: None,
        };
        let server = tools::server(&models, choices).unwrap();
        let names = |name: &str| {
            let tool = server.tools.iter().find(|tool| tool.title == name);
            tool.unwrap().parameters["properties"]["model"]["enum"].clone()
        };
        [names("make_image"), names("make_video")]
    };
    let images = json!(["painter", "sketcher"]);
    let videos = json!(["filmer", "animator"]);
    assert_eq!(offered("", ""), [images.clone(), videos.clone()]);
    assert_eq!(offered("animator", "sketcher"), [images.clone(), videos]);
    assert_eq!(
        offered("", "animator"),
        [images, json!(["animator", "filmer"])]
    );
}

#[tokio::test]
async fn a_video_is_followed_until_its_file_is_stored() {
    let setup = setup(Format::Responses).await;
    setup.llama_lb.lock().media.states = [
        state(json!({"status": "queued"})),
        (StatusCode::BAD_GATEWAY, json!({})),
        state(json!({"status": "in_progress", "progress": 42.7})),
    ]
    .into();
    let id = setup.film().await;
    let made = &setup.made()[0];
    assert_eq!(made.path, "/v1/videos");
    assert_eq!(
        made.fields,
        json!({"model": "filmer", "prompt": "Waves", "seconds": 5})
    );
    let running = setup.video_until(&id, "running").await;
    assert_eq!(
        (&running["progress"], &running["file"]),
        (&json!(42), &Value::Null)
    );
    assert_eq!(setup.video("ben", &id).await.0, 404);

    // The conversation is not blocked meanwhile.
    setup.reply(said(Format::Responses, "Ok."));
    assert_eq!(setup.say("Hi").await.last().unwrap().0, "done");
    let asked = setup.asked(0).to_string();
    assert!(
        asked.contains("[The model filmer made a video for this message.]"),
        "{asked}"
    );

    setup.llama_lb.lock().media.states = [state(json!({"status": "completed"}))].into();
    let done = setup.video_until(&id, "done").await;
    let file = &done["file"];
    assert_eq!(
        (&file["mime"], &file["size"], &done["progress"]),
        (&json!("video/mp4"), &json!(MP4.len()), &json!(100))
    );
    let path = format!("/api/files/{}", file["id"].as_str().unwrap());
    let request = setup.http.get(format!("{}{path}", setup.url));
    let request = request.header("cookie", "llama_chat_session=ana");
    let part = request.header("range", "bytes=4-7").send().await.unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(
        part.headers()["content-range"],
        format!("bytes 4-7/{}", MP4.len())
    );
    assert_eq!(part.headers()["content-type"], "video/mp4");
    assert_eq!(part.bytes().await.unwrap(), "ftyp");
    let whole = setup.get("ana", &path).await;
    assert_eq!(whole.headers()["accept-ranges"], "bytes");
    assert_eq!(whole.bytes().await.unwrap(), MP4);
    assert_eq!(setup.llama_lb.lock().media.cancelled, Vec::<String>::new());
}

#[tokio::test]
async fn a_video_survives_a_restart() {
    let setup = setup(Format::Responses).await;
    let id = setup.film().await;
    let app = &setup.app.app;
    app.stop.cancel();
    app.answers.close();
    timeout(Duration::from_secs(5), app.answers.wait())
        .await
        .unwrap();
    setup.llama_lb.lock().media.states = [state(json!({"status": "completed"}))].into();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(setup.video("ana", &id).await.1["file"], Value::Null);

    // The same database, with a new server.
    let next = testing::app_with(app.db.clone(), |config| {
        config.llama_lb.url.clone_from(&setup.llama_lb.url);
    });
    jobs::resume(&next).await.unwrap();
    let done = setup.video_until(&id, "done").await;
    assert_eq!(done["file"]["name"], "video.mp4");
    assert_eq!(setup.llama_lb.lock().media.cancelled, Vec::<String>::new());
}

#[tokio::test]
async fn a_video_can_be_cancelled() {
    let setup = setup(Format::Responses).await;
    let id = setup.film().await;
    let delete = async |who: &str| {
        let request = setup.http.delete(format!("{}/api/videos/{id}", setup.url));
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat");
        request.send().await.unwrap().status().as_u16()
    };
    assert_eq!(delete("ben").await, 404);
    assert_eq!(delete("ana").await, 204);
    let (_, video) = setup.video("ana", &id).await;
    assert_eq!(
        (&video["status"], &video["error"]),
        (&json!("failed"), &json!("cancelled"))
    );
    setup.until_cancelled().await;
}

#[tokio::test]
async fn a_video_that_nobody_wants_is_cancelled() {
    for replaced in [false, true] {
        let setup = setup(Format::Responses).await;
        let id = setup.film().await;
        if replaced {
            let start = (StatusCode::TOO_MANY_REQUESTS, json!({}));
            setup.llama_lb.lock().media.start = Some(start);
            let events = setup.send(json!({"again": true})).await;
            assert_eq!(events[0].1["error"], "model-busy");
        } else {
            let db = &setup.app.app.db;
            let deleted = db.delete_conversation(setup.user, &setup.chat).await;
            assert!(deleted.unwrap());
        }
        setup.until_cancelled().await;
        assert_eq!(setup.video("ana", &id).await.0, 404);
    }
}

#[tokio::test]
async fn says_why_there_is_no_video() {
    let gone = (StatusCode::NOT_FOUND, Vec::new());
    let of = |error: Value| state(json!({"status": "failed", "error": error}));
    for (state, file, code, message) in [
        (
            of(json!({"code": "backend_lost"})),
            None,
            "video-lost",
            Value::Null,
        ),
        (
            of(json!({"code": "x", "message": "no memory"})),
            None,
            "model-failed",
            json!("no memory"),
        ),
        (
            (StatusCode::NOT_FOUND, json!({})),
            None,
            "video-lost",
            Value::Null,
        ),
        (
            (StatusCode::UNAUTHORIZED, json!({})),
            None,
            "video-lost",
            Value::Null,
        ),
        (
            state(json!({"status": "completed"})),
            Some(gone),
            "video-expired",
            Value::Null,
        ),
    ] {
        let setup = setup(Format::Responses).await;
        {
            let mut lb = setup.llama_lb.lock();
            lb.media.states = [state].into();
            if file.is_some() {
                lb.media.file = file;
            }
        }
        let id = setup.film().await;
        let video = setup.video_until(&id, "failed").await;
        assert_eq!(
            (&video["error"], &video["message"]),
            (&json!(code), &message)
        );
    }
}

#[tokio::test]
async fn a_chat_model_starts_a_video() {
    let format = Format::Completions;
    let setup = setup(format).await;
    setup.llama_lb.lock().media.states = [state(json!({"status": "completed"}))].into();
    let input = r#"{"prompt": "It walks", "pictures": [1], "seconds": 900}"#;
    setup.reply(called(format, &[("media__make_video", input)]));
    setup.reply(said(format, "Wait."));
    let events = setup.upload_ok(json!({"text": "Film it"}), &[PNG]).await;
    let result = events.iter().find(|(name, _)| name == "tool_result");
    let id = result.unwrap().1["videos"][0].as_str().unwrap();
    let made = &setup.made()[0];
    let expected = json!({"model": "filmer", "prompt": "It walks", "seconds": "60"});
    assert_eq!(made.fields, expected);
    assert_eq!(
        made.files,
        [("first_frame".into(), "image/png".into(), PNG.to_vec())]
    );
    setup.video_until(id, "done").await;
    let items = setup.items().await;
    let stored = items
        .iter()
        .find(|item| item["type"] == "function_call_output");
    let shown = &stored.unwrap()[EXTRA];
    assert_eq!(shown["videos"], json!([id]));
    assert_eq!(shown["model"], "filmer");
}

#[tokio::test]
async fn full_storage_stops_everything_but_text() {
    let format = Format::Completions;
    let setup = setup_with(format, |config| config.limits.storage_mb_per_user = 1).await;
    let db = &setup.app.app.db;
    let mut large = PNG.to_vec();
    large.resize((1 << 20) - 1, 0);
    // Files of others do not count.
    let ben = db.session_user("ben").await.unwrap().unwrap().id;
    let theirs = db
        .add_conversation(ben, "", "m".into(), &[], &[])
        .await
        .unwrap()
        .id;
    db.append_items(ben, &theirs, &[user_item("Hi")])
        .await
        .unwrap();
    let file = File {
        name: "x".into(),
        mime: "image/png".into(),
        content: large.clone(),
    };
    db.add_file(ben, &theirs, &file).await.unwrap().unwrap();

    // One byte is left, and what begins now is still stored.
    let order = json!({"kind": "image", "model": "painter"});
    setup.reply(said(format, "Nice."));
    setup.upload_ok(json!({"text": "One"}), &[&large]).await;
    let events = setup.send(json!({"text": "Two", "media": order})).await;
    assert_eq!(names(&events), ["media", "done"]);

    let before = setup.items().await;
    let full = (507, "storage-full".to_owned());
    let video = json!({"kind": "video", "model": "filmer"});
    for body in [
        json!({"text": "Three", "media": order}),
        json!({"text": "Three", "media": video}),
        // The old answer stays.
        json!({"again": true}),
    ] {
        assert_eq!(setup.refused("ana", body).await, full);
    }
    let response = setup.upload(&json!({"text": "Three"}), &[PNG]).await;
    assert_eq!(response.status(), 507);
    assert_eq!((setup.items().await, setup.made().len()), (before, 1));

    let input = r#"{"prompt": "A cat", "format": "square"}"#;
    setup.reply(called(format, &[("media__make_image", input)]));
    setup.reply(said(format, "Sorry."));
    let events = setup.say("Draw").await;
    assert_eq!(events.last().unwrap().0, "done");
    let result = events.iter().find(|(name, _)| name == "tool_result");
    let output = result.unwrap().1["output"].as_str().unwrap();
    assert!(output.contains("storage of the user is full"), "{output}");
    assert_eq!(setup.made().len(), 1);

    db.delete_conversation(setup.user, &setup.chat)
        .await
        .unwrap();
    assert!(!setup.app.app.is_storage_full(setup.user).await.unwrap());
}

#[tokio::test]
async fn storage_can_be_unlimited() {
    let setup = setup_with(Format::Completions, |config| {
        config.limits.storage_mb_per_user = 0;
    })
    .await;
    let order = json!({"kind": "image", "model": "painter"});
    let events = setup.send(json!({"text": "One", "media": order})).await;
    assert_eq!(names(&events), ["media", "done"]);
}
