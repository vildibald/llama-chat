use super::*;
use crate::db::Note;

const TOOLS: [&str; 4] = [
    "memory__save",
    "memory__delete",
    "memory__search",
    "memory__read",
];

async fn setup(format: Format) -> Setup {
    Setup::with(format, NONE, |config| config.memory.enabled = true).await
}

impl Setup {
    async fn notes(&self) -> Vec<Note> {
        self.app.app.db.notes(self.user).await.unwrap()
    }

    /// Lets the model call a tool, and returns what it gets.
    async fn call(&self, format: Format, tool: &str, arguments: Value) -> (String, bool) {
        self.reply(called(format, &[(tool, &arguments.to_string())]));
        self.reply(said(format, "Good."));
        let events = self.say("Go").await;
        let result = events.iter().find(|(name, _)| name == "tool_result");
        let (_, result) = result.expect("the tool did not run");
        let text = result["output"].as_str().unwrap().to_owned();
        (text, result["is_error"] == true)
    }

    /// Begins another conversation, in which all others are earlier ones.
    async fn begin(&mut self) {
        let db = &self.app.app.db;
        let added = db.add_conversation(self.user, "", "m".into(), &[], &[]);
        self.chat = added.await.unwrap().id;
    }

    async fn change_memory(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        self.change_as("ana", method, path, body).await
    }

    async fn change_as(
        &self,
        who: &str,
        method: reqwest::Method,
        path: &str,
        body: Value,
    ) -> (u16, Value) {
        let url = format!("{}/api/memory{path}", self.url);
        let request = self.http.request(method, url).json(&body);
        let request = request
            .header("cookie", format!("llama_chat_session={who}"))
            .header("x-requested-with", "llama-chat");
        let response = request.send().await.unwrap();
        let status = response.status().as_u16();
        (status, response.json().await.unwrap_or_default())
    }
}

#[tokio::test]
async fn a_note_is_there_in_the_next_conversation() {
    for format in FORMATS {
        let mut setup = setup(format).await;
        let (text, _) = setup
            .call(format, TOOLS[0], json!({"text": "Works\nwith Rust"}))
            .await;
        let id = setup.notes().await[0].id;
        assert_eq!(text, format!("Saved as note {id}."));
        let first = setup.asked(0);
        assert_eq!(first[0]["role"], "user", "nothing is known yet");
        // The beginning stays the same during an answer.
        assert_eq!(setup.asked(1)[0], first[0]);

        setup.begin().await;
        setup.reply(said(format, "Hi."));
        setup.say("Hello").await;
        let asked = setup.asked(2);
        assert_eq!(asked[0]["role"], "system");
        let note = format!("<notes>\\n{id}: Works with Rust\\n</notes>");
        assert!(asked[0].to_string().contains(&note), "{asked}");
        assert_eq!(asked[1]["role"], "user");
        assert_eq!(setup.offered(2), TOOLS);
        // They are not a part of the conversation.
        let items = json!(setup.items().await).to_string();
        assert!(!items.contains("Rust"), "{items}");
    }
}

#[tokio::test]
async fn notes_are_replaced_and_deleted() {
    let format = Format::Responses;
    let setup = setup(format).await;
    let (text, is_error) = setup.call(format, TOOLS[1], json!({"note": 1})).await;
    assert_eq!((text.as_str(), is_error), ("There are no notes yet.", true));
    // Small models give every argument.
    let save = json!({"text": "Lives in Brno", "replaces": 0});
    setup.call(format, TOOLS[0], save).await;
    let id = setup.notes().await[0].id;
    let save = json!({"text": "Lives in Wien", "replaces": id.to_string()});
    let (_, is_error) = setup.call(format, TOOLS[0], save).await;
    assert!(!is_error);
    let notes = setup.notes().await;
    assert_eq!((notes.len(), notes[0].text.as_str()), (1, "Lives in Wien"));

    let wrong = json!({"text": "x", "replaces": id + 1});
    let (text, is_error) = setup.call(format, TOOLS[0], wrong).await;
    let expected = format!("There is no such note. These are the notes:\n{id}: Lives in Wien");
    assert_eq!((text, is_error), (expected, true));
    let (text, _) = setup
        .call(format, TOOLS[0], json!({"text": "x".repeat(301)}))
        .await;
    assert!(text.contains("301 characters"), "{text}");
    let (_, is_error) = setup.call(format, TOOLS[1], json!({"note": id})).await;
    assert!(!is_error);
    assert_eq!(setup.notes().await, []);
}

#[tokio::test]
async fn finds_and_reads_an_earlier_conversation() {
    let format = Format::Completions;
    let mut setup = setup(format).await;
    setup.reply(said(format, "Take the hose of 20 m."));
    setup.say("Which hose for the garden?").await;
    let earlier = setup.chat[..8].to_owned();
    setup.begin().await;
    let words = json!({"words": "gardens"});
    let (text, _) = setup.call(format, TOOLS[2], words.clone()).await;
    let expected = format!("Conversation {earlier}, ");
    assert!(text.contains(&expected), "{text}");
    assert!(text.contains(": \"Which hose for the garden?\"\n- Which hose"));
    let (latest, _) = setup.call(format, TOOLS[2], json!({"words": ""})).await;
    assert!(latest.contains(&expected) && !latest.contains(&setup.chat[..8]));
    let (nothing, is_error) = setup
        .call(format, TOOLS[2], json!({"words": "submarine"}))
        .await;
    assert!(nothing.starts_with("Nothing found.") && !is_error);

    let read = json!({"conversation": earlier});
    let (text, _) = setup.call(format, TOOLS[3], read.clone()).await;
    let said = "User: Which hose for the garden?\n\nAssistant: Take the hose of 20 m.";
    assert!(text.contains(said), "{text}");
    assert!(text.ends_with("This is the end.]"));
    for wrong in [json!({}), json!({"conversation": "%"})] {
        assert!(setup.call(format, TOOLS[3], wrong).await.1);
    }
    let far = json!({"conversation": earlier, "start": 5000});
    assert!(setup.call(format, TOOLS[3], far).await.1);

    // Someone else finds nothing of it.
    let db = &setup.app.app.db;
    let ben = db.ensure_user(2, "ben").await.unwrap();
    let ben = db.user(ben).await.unwrap();
    for (tool, arguments) in [(TOOLS[2], words), (TOOLS[3], read)] {
        let arguments = arguments.as_object().unwrap();
        let output = crate::memory::call(db, &ben, "", tool, arguments).await;
        assert!(!output.text.contains("hose"), "{}", output.text);
    }
}

#[tokio::test]
async fn switched_off_nothing_is_used() {
    let format = Format::Responses;
    let on = |setup: &Setup, at: usize| {
        let has_tools = !setup.offered(at).is_empty();
        assert_eq!(setup.asked(at)[0]["role"] == "system", has_tools);
        has_tools
    };
    let mut setup = setup(format).await;
    setup.app.app.db.add_note(setup.user, "A").await.unwrap();
    setup.reply(said(format, "Hi."));
    setup.say("Hello").await;
    assert!(on(&setup, 0));

    // For a conversation, also if the model calls the tool all the same.
    let off = ["memory".to_owned()];
    setup
        .change(Change {
            tools_off: Some(&off),
            ..Change::default()
        })
        .await;
    let (text, is_error) = setup.call(format, TOOLS[0], json!({"text": "B"})).await;
    assert_eq!(text, "There is no tool \"memory__save\".");
    assert!(is_error && !on(&setup, 1));

    // For the user.
    setup.begin().await;
    let switch = |on: bool| setup.change_memory(reqwest::Method::PUT, "", json!({"on": on}));
    assert_eq!(switch(false).await.0, 204);
    setup.reply(said(format, "Hi."));
    setup.say("Hello").await;
    assert!(!on(&setup, 3));
    let tools = setup.get("ana", "/api/tools").await.text().await.unwrap();
    assert!(!tools.contains(TOOLS[0]));
    let shown: Value = setup.get("ana", "/api/memory").await.json().await.unwrap();
    assert_eq!(
        (&shown["on"], &shown["notes"][0]["text"]),
        (&json!(false), &json!("A"))
    );
    assert_eq!(switch(true).await.0, 204);
    let tools = setup.get("ana", "/api/tools").await.text().await.unwrap();
    assert!(tools.contains(TOOLS[0]));
    assert_eq!(setup.notes().await.len(), 1);

    // For the server.
    let setup = Setup::with(format, NONE, |config| config.memory.enabled = false).await;
    setup.app.app.db.add_note(setup.user, "A").await.unwrap();
    setup.reply(said(format, "Hi."));
    setup.say("Hello").await;
    assert!(!on(&setup, 0));
    let me: Value = setup.get("ana", "/auth/me").await.json().await.unwrap();
    assert_eq!(me["memory"], false);
}

#[tokio::test]
async fn notes_and_skills_share_a_message() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("tone");
    std::fs::create_dir(&path).unwrap();
    let main = "---\nname: tone\ndescription: How to write\n---\nBe brief.\n";
    std::fs::write(path.join("SKILL.md"), main).unwrap();
    let format = Format::Responses;
    let setup = Setup::with(format, NONE, |config| {
        config.memory.enabled = true;
        config.skills.path = Some(folder.path().into());
    })
    .await;
    setup.app.app.db.add_note(setup.user, "A").await.unwrap();
    let skills = ["tone".to_owned()];
    setup
        .change(Change {
            skills: Some(&skills),
            ..Change::default()
        })
        .await;
    setup.reply(said(format, "Hi."));
    setup.say("Hello").await;
    let asked = setup.asked(0);
    let text = asked[0].to_string();
    assert!(
        text.contains("Be brief.") && text.contains(": A\\n"),
        "{text}"
    );
    assert_eq!(asked[1]["role"], "user");
}

#[tokio::test]
async fn users_change_only_their_notes() {
    use reqwest::Method;
    let setup = setup(Format::Responses).await;
    let text = |text: &str| json!({"text": text});
    let (status, note) = setup
        .change_memory(Method::POST, "/notes", text(" Likes tea "))
        .await;
    assert_eq!((status, &note["text"]), (200, &json!("Likes tea")));
    let path = format!("/notes/{}", note["id"]);
    for (method, path) in [(Method::PUT, &path), (Method::DELETE, &path)] {
        let (status, _) = setup.change_as("ben", method, path, text("x")).await;
        assert_eq!(status, 404);
    }
    setup
        .change_as("ben", Method::DELETE, "/notes", json!(null))
        .await;
    let bens: Value = setup.get("ben", "/api/memory").await.json().await.unwrap();
    assert_eq!(bens, json!({"on": true, "notes": []}));
    assert_eq!(setup.get("nobody", "/api/memory").await.status(), 401);
    for wrong in [
        text(" "),
        text(&"x".repeat(301)),
        json!({}),
        json!({"text": "a", "b": 1}),
    ] {
        assert_eq!(
            setup
                .change_memory(Method::POST, "/notes", wrong.clone())
                .await
                .0,
            400
        );
        assert_eq!(setup.change_memory(Method::PUT, &path, wrong).await.0, 400);
    }
    let (_, note) = setup
        .change_memory(Method::PUT, &path, text("Likes rum"))
        .await;
    assert_eq!(note["text"], "Likes rum");
    assert_eq!(
        setup
            .change_memory(Method::DELETE, &path, json!(null))
            .await
            .0,
        204
    );
    for i in 0..100 {
        let (status, _) = setup
            .change_memory(Method::POST, "/notes", text(&format!("n{i}")))
            .await;
        assert_eq!(status, 200);
    }
    let full = (400, json!({"error": "too-many-notes"}));
    assert_eq!(
        setup
            .change_memory(Method::POST, "/notes", text("more"))
            .await,
        full
    );
    assert_eq!(
        setup
            .change_memory(Method::DELETE, "/notes", json!(null))
            .await
            .0,
        204
    );
    assert_eq!(setup.notes().await, []);
}
