//! Documents that come with a message.

use reqwest::multipart::{Form, Part};

use super::*;
use crate::{documents::READER, media::Order};

/// Like chat-docs: the text of a file is `read` and its size, and one with `!` cannot be read.
struct Docs {
    is_there: bool,
}

const WITH_DOCS: Option<Docs> = Some(Docs { is_there: true });

impl Tools for Docs {
    fn servers(&self) -> Vec<Server> {
        Vec::new()
    }

    fn has(&self, name: &str) -> bool {
        self.is_there && name == READER
    }

    fn call<'a>(&'a self, name: &'a str, arguments: Map<String, Value>) -> tools::Call<'a> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        assert_eq!(name, READER);
        let content = STANDARD.decode(arguments["content"].as_str().unwrap());
        let content = content.unwrap();
        Box::pin(async move {
            if content.contains(&b'!') {
                return Output::error("It has no text.");
            }
            Output {
                files: vec![File {
                    name: "text.txt".into(),
                    mime: "text/plain".into(),
                    content: format!("read {}", content.len()).into(),
                }],
                ..Output::default()
            }
        })
    }
}

impl Setup {
    async fn attach(&self, message: Value, files: &[(&str, &[u8])]) -> reqwest::Response {
        let mut form = Form::new().text("message", message.to_string());
        for (name, content) in files {
            let part = Part::bytes(content.to_vec()).file_name((*name).to_owned());
            form = form.part("file", part);
        }
        let url = format!("{}/api/conversations/{}/messages", self.url, self.chat);
        let request = self.http.post(url).multipart(form);
        let request = request
            .header("cookie", "llama_chat_session=ana")
            .header("x-requested-with", "llama-chat");
        request.send().await.unwrap()
    }

    async fn attach_ok(&self, message: Value, files: &[(&str, &[u8])]) -> Events {
        let response = self.attach(message, files).await;
        assert_eq!(response.status(), 200);
        parse(&response.text().await.unwrap())
    }
}

/// The text of the last message to the model.
fn last_text(asked: &Value) -> String {
    let content = &asked.as_array().unwrap().last().unwrap()["content"];
    let parts = content.as_array().into_iter().flatten();
    let parts: String = parts.filter_map(|part| part["text"].as_str()).collect();
    content.as_str().map_or(parts, str::to_owned)
}

#[tokio::test]
async fn a_model_reads_attached_documents() {
    for format in FORMATS {
        let setup = Setup::with_tools(format, WITH_DOCS).await;
        setup.reply(said(format, "Ok."));
        let files: [(&str, &[u8]); 3] = [
            ("C:\\me/notes.v2.md", "# Čaj".as_bytes()),
            ("cat.jpg", b"\x89PNG\r\n\x1a\nmine"),
            ("Plan.XLSX", b"PK\x03\x04..."),
        ];
        let events = setup.attach_ok(json!({"text": "Sum up"}), &files).await;
        assert_eq!(events[0].0, "question");
        let shown = events[0].1["files"].as_array().unwrap();
        let shown: Vec<_> = shown
            .iter()
            .map(|file| {
                let text = |field: &str| file[field].as_str().unwrap();
                (text("name"), text("mime"), file["chars"].as_u64())
            })
            .collect();
        let sheet = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
        let expected = [
            ("cat.png", "image/png", None),
            ("notes.v2.md", "text/plain", Some(5)),
            ("Plan.XLSX", sheet, Some(6)),
        ];
        assert_eq!(shown, expected);

        let text = last_text(&setup.asked(0));
        let expected = "Sum up\n\n[The user has attached picture 1. You cannot see it.]\n\n\
             [The user has attached file 1: \"notes.v2.md\"]\n# Čaj\n[End of file 1]\n\n\
             [The user has attached file 2: \"Plan.XLSX\"]\nread 7\n[End of file 2]";
        assert_eq!(text, expected);
        let body = setup.llama_lb.lock().asked[0].body.to_string();
        assert!(!body.contains("read_file"), "{body}");

        // The original is a download for its owner, and never a page.
        let id = events[0].1["files"][1]["id"].as_str().unwrap();
        let file = setup.file("ana", id).await;
        assert_eq!(file.headers()["content-type"], "application/octet-stream");
        assert_eq!(file.bytes().await.unwrap(), "# Čaj".as_bytes());
        assert_eq!(setup.file("ben", id).await.status(), 404);

        // It stays in the conversation, with its number.
        setup.reply(said(format, "Ok."));
        let events = setup.attach_ok(json!({}), &[("b.txt", b"b")]).await;
        assert_eq!(events.last().unwrap().0, "done");
        let asked = setup.asked(1);
        assert!(asked[0].to_string().contains("# Čaj"), "{asked}");
        assert!(last_text(&asked).starts_with("[The user has attached file 3: \"b.txt\"]\nb\n"));
        assert!(!asked.to_string().contains("llama_chat"), "{asked}");
    }
}

#[tokio::test]
async fn a_model_reads_on_in_a_long_document() {
    for format in FORMATS {
        let setup = Setup::with_tools(format, WITH_DOCS).await;
        let arguments = r#"{"file": 1, "start": 40000}"#;
        setup.reply(called(format, &[("files__read_file", arguments)]));
        setup.reply(said(format, "Ok."));
        let long = "a".repeat(40_000) + "the end";
        let files: [(&str, &[u8]); 1] = [("long.txt", long.as_bytes())];
        let events = setup.attach_ok(json!({"text": "Read"}), &files).await;
        let output = &events.iter().find(|(name, _)| name == "tool_result");
        let output = output.unwrap().1["output"].as_str().unwrap();
        assert!(output.starts_with("the end\n[Characters 40000 to 40007 of 40007"));

        let text = last_text(&setup.asked(0));
        let note = "[The user has attached file 1: \"long.txt\", 40007 characters. Here are the \
                    first 40000]\naaa";
        assert!(text.contains(note), "{}", &text[..200]);
        assert!(!text.contains("the end"));
        let body = setup.llama_lb.lock().asked[0].body["tools"].to_string();
        assert!(body.contains("files__read_file"), "{body}");

        // Whoever switches it off, does not have it.
        let off = ["files".to_owned()];
        let change = Change {
            tools_off: Some(&off),
            ..Change::default()
        };
        setup.change(change).await;
        setup.reply(said(format, "Ok."));
        setup.say("And now?").await;
        let body = setup.llama_lb.lock().asked[2].body["tools"].to_string();
        assert!(!body.contains("files__read_file"), "{body}");
    }
}

#[tokio::test]
async fn unreadable_files_change_nothing() {
    let setup = Setup::with_tools(Format::Responses, WITH_DOCS).await;
    let order = Order {
        kind: Kind::Image,
        model: "m".into(),
        size: None,
        n: None,
        seconds: None,
    };
    let refused = |files: Vec<(&'static str, &'static [u8])>, message: Value| {
        let setup = &setup;
        async move {
            let response = setup.attach(message, &files).await;
            let status = response.status().as_u16();
            let body: Value = response.json().await.unwrap();
            let text = |field: &str| body[field].as_str().unwrap_or_default().to_owned();
            (status, text("error"), text("message"))
        }
    };
    for (name, content, reason) in [
        ("a.pdf", &b"%PDF-1.4 !"[..], "a.pdf: It has no text."),
        ("a.exe", b"MZ\0\0", "a.exe: It is no PDF"),
        ("a.doc", b"\xd0\xcf\x11\xe0", "a.doc: It is protected"),
        ("a.rtf", b"{\\rtf1}", "a.rtf: Save it as"),
        ("a.txt", b" \n", "a.txt: It is empty."),
    ] {
        let (status, code, message) = refused(vec![(name, content)], json!({"text": "a"})).await;
        assert_eq!((status, code.as_str()), (415, "unreadable-file"), "{name}");
        assert!(message.starts_with(reason), "{message}");
    }
    let (status, code, _) = refused(vec![("a", b"a"); 5], json!({"text": "a"})).await;
    assert_eq!((status, code.as_str()), (400, "too-many-files"));
    let media = json!({"text": "a", "media": order});
    let (status, code, _) = refused(vec![("a", b"a")], media).await;
    assert_eq!((status, code.as_str()), (415, "not-a-picture"));
    assert_eq!(setup.items().await, Vec::<Value>::new());
}

#[tokio::test]
async fn without_chat_docs_only_text_can_be_read() {
    let setup = Setup::with_tools(Format::Responses, Some(Docs { is_there: false })).await;
    let response = setup.attach(json!({}), &[("a.pdf", b"%PDF-1.4")]).await;
    let body: Value = response.json().await.unwrap();
    let reason = "a.pdf: This server cannot read this type of file.";
    assert_eq!(body, json!({"error": "unreadable-file", "message": reason}));

    setup.reply(said(Format::Responses, "Ok."));
    let events = setup.attach_ok(json!({}), &[("a.csv", b"a,b")]).await;
    // Without a text, the file gives the title.
    let done = &events.last().unwrap().1;
    assert_eq!(done["conversation"]["title"], "a.csv");
}

#[tokio::test]
async fn texts_need_space_and_go_with_their_message() {
    let setup = Setup::with_tools(Format::Responses, WITH_DOCS).await;
    let db = &setup.app.app.db;
    setup.reply(said(Format::Responses, "Ok."));
    let text = "č".repeat(500);
    setup
        .attach_ok(json!({}), &[("a.txt", text.as_bytes())])
        .await;
    assert_eq!(db.stored_bytes(setup.user).await.unwrap(), 2000);
    assert_eq!(db.texts(setup.user, &setup.chat).await.unwrap().len(), 1);
    assert!(
        db.texts(setup.user + 1, &setup.chat)
            .await
            .unwrap()
            .is_empty()
    );
    db.delete_conversation(setup.user, &setup.chat)
        .await
        .unwrap();
    assert_eq!(db.stored_bytes(setup.user).await.unwrap(), 0);
}

/// Like chat-docs, with tools that make and change files.
#[derive(Clone, Default)]
struct Office(Arc<Mutex<Vec<(String, Value)>>>);

impl Tools for Office {
    fn servers(&self) -> Vec<Server> {
        let tool = |name: &str| Tool {
            name: name.into(),
            title: name.into(),
            description: String::new(),
            parameters: json!({"type": "object"}),
        };
        vec![Server {
            name: "docs".into(),
            online: true,
            tools: ["docs__make", "docs__edit_docx", "docs__read_docx"]
                .map(tool)
                .into(),
        }]
    }

    fn call<'a>(&'a self, name: &'a str, arguments: Map<String, Value>) -> tools::Call<'a> {
        let count = {
            let mut calls = self.0.lock().unwrap();
            calls.push((name.to_owned(), arguments.into()));
            calls.len()
        };
        let kind = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
        let is_reader = name == "docs__read_docx";
        Box::pin(async move {
            if is_reader {
                return Output {
                    text: "[Title] Plan".into(),
                    ..Output::default()
                };
            }
            Output {
                text: "Done".into(),
                files: vec![File {
                    name: "b.docx".into(),
                    mime: kind.into(),
                    content: format!("PK{count}").into(),
                }],
                ..Output::default()
            }
        })
    }
}

#[tokio::test]
async fn a_model_changes_files_by_their_number() {
    for format in FORMATS {
        let office = Office::default();
        let setup = Setup::with_tools(format, Some(office.clone())).await;
        let edit = |file: &str| format!(r#"{{"file": {file}, "edits": []}}"#);
        setup.reply(called(
            format,
            &[
                ("skills__load", r#"{"name":"edit-docx"}"#),
                ("docs__make", "{}"),
            ],
        ));
        // What was just made, then what came of that, that of the user, and one that is not there.
        setup.reply(called(format, &[("docs__edit_docx", &edit("2"))]));
        setup.reply(called(format, &[("docs__edit_docx", &edit("\"3\""))]));
        setup.reply(called(format, &[("docs__edit_docx", &edit("1"))]));
        setup.reply(called(format, &[("docs__edit_docx", &edit("9"))]));
        setup.reply(said(format, "Ok."));
        let files: [(&str, &[u8]); 1] = [("a.txt", b"text")];
        let events = setup.attach_ok(json!({"text": "Change it"}), &files).await;
        assert_eq!(events.last().unwrap().0, "done");

        let calls = office.0.lock().unwrap().clone();
        // "PK1" and "PK2" in base64.
        let file = |name: &str, content: &str| {
            let call = json!({"file": {"name": name, "content": content}, "edits": []});
            ("docs__edit_docx".to_owned(), call)
        };
        let expected = [
            ("docs__make".to_owned(), json!({})),
            file("b.docx", "UEsx"),
            file("b.docx", "UEsy"),
            file("a.txt", "dGV4dA=="),
        ];
        assert_eq!(calls, expected);

        let asked = setup.asked(5).to_string();
        for number in 2..=5 {
            let note = format!("is file {number}.]");
            assert!(asked.contains(&note), "{asked}");
        }
        assert!(
            asked.contains("There is no such file. Set file to a number: 1 is"),
            "{asked}"
        );
        // Neither the model nor the history gets the content.
        assert!(!asked.contains("UEsx"), "{asked}");
        assert!(!json!(setup.items().await).to_string().contains("UEsx"));
    }
}

#[tokio::test]
async fn a_model_looks_into_a_file_that_a_tool_has_made() {
    for format in FORMATS {
        let office = Office::default();
        let setup = Setup::with_tools(format, Some(office.clone())).await;
        let load = ("skills__load", r#"{"name":"read-docx"}"#);
        setup.reply(called(format, &[load, ("docs__make", "{}")]));
        setup.reply(called(format, &[("docs__read_docx", r#"{"file": 1}"#)]));
        setup.reply(said(format, "Ok."));
        setup.say("Make it and look").await;
        // "PK1" in base64.
        let file = json!({"file": {"name": "b.docx", "content": "UEsx"}});
        let calls = office.0.lock().unwrap().clone();
        assert_eq!(calls[1], ("docs__read_docx".to_owned(), file));
        let offered = setup.offered(1);
        assert!(offered.contains(&"docs__read_docx".to_owned()));
        assert!(!offered.contains(&"docs__edit_docx".to_owned()));
        let asked = setup.asked(2).to_string();
        assert!(asked.contains("[Title] Plan"), "{asked}");
        assert!(!asked.contains("UEsx"), "{asked}");
    }
}

#[tokio::test]
async fn only_files_of_the_conversation_can_be_changed() {
    let office = Office::default();
    let mut setup = Setup::with_tools(Format::Responses, Some(office.clone())).await;
    // Another conversation has a file.
    setup.reply(called(Format::Responses, &[("docs__make", "{}")]));
    setup.reply(said(Format::Responses, "Ok."));
    setup.say("Make it").await;
    let db = &setup.app.app.db;
    let other = db.add_conversation(setup.user, "", "m".into(), &[], &[]);
    setup.chat = other.await.unwrap().id;
    setup.reply(called(
        Format::Responses,
        &[("skills__load", r#"{"name":"edit-docx"}"#)],
    ));
    setup.reply(called(
        Format::Responses,
        &[("docs__edit_docx", r#"{"file": 1}"#)],
    ));
    setup.reply(said(Format::Responses, "Ok."));
    setup.say("Change it").await;
    let asked = setup.asked(4).to_string();
    assert!(
        asked.contains("There is no file in this conversation."),
        "{asked}"
    );
    assert_eq!(office.0.lock().unwrap().len(), 1);
}
