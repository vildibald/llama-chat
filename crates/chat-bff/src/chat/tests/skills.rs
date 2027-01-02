use super::*;
use crate::config;

/// The skill `drawing`, which has the tools of the server docs and a file, and `tone` without tools.
async fn setup(format: Format) -> (Setup, McpMock) {
    let folder = tempfile::tempdir().unwrap();
    for (name, metadata, text) in [
        (
            "drawing",
            "metadata: {llama-chat-tools: docs__picture docs__page}\n",
            "Use blue.",
        ),
        ("tone", "", "Be brief."),
    ] {
        let path = folder.path().join(name);
        std::fs::create_dir(&path).unwrap();
        let main = format!("---\nname: {name}\ndescription: About {name}\n{metadata}---\n{text}\n");
        std::fs::write(path.join("SKILL.md"), main).unwrap();
    }
    std::fs::write(folder.path().join("drawing/style.md"), "Thin lines.").unwrap();
    let (setup, docs, _web) = with_servers(format, |config| {
        config.skills = config::Skills {
            path: Some(folder.path().into()),
            built_in: true,
        };
    })
    .await;
    (setup, docs)
}

impl Setup {
    /// The names of the tools in a request to the model.
    pub(super) fn offered(&self, at: usize) -> Vec<String> {
        let tools = self.llama_lb.lock().asked[at].body["tools"].clone();
        let tools = tools.as_array().cloned().unwrap_or_default().into_iter();
        let name = |tool: Value| {
            let name = if tool["function"].is_null() {
                &tool["name"]
            } else {
                &tool["function"]["name"]
            };
            name.as_str().unwrap().to_owned()
        };
        tools.map(name).collect()
    }
}

const WEB: [&str; 2] = ["web__search", "web__fail"];

#[tokio::test]
async fn a_loaded_skill_brings_its_tools_and_a_file() {
    for format in FORMATS {
        let (setup, docs) = setup(format).await;
        let load = ("skills__load", r#"{"name":"drawing"}"#);
        // The second call comes too early.
        setup.reply(called(format, &[load, ("docs__page", "{}")]));
        let read = (
            "skills__read_file",
            r#"{"name":"drawing","path":"style.md"}"#,
        );
        setup.reply(called(format, &[read, ("docs__page", "{}")]));
        setup.reply(said(format, "Look."));
        let events = setup.say("Draw").await;
        assert_eq!(events.last().unwrap().0, "done");

        assert_eq!(setup.offered(0), [&["skills__load"], &WEB[..]].concat());
        let first = setup.llama_lb.lock().asked[0].body.to_string();
        assert!(first.contains("- drawing: About drawing"), "{first}");
        assert!(!first.contains("Use blue."), "{first}");
        let all = [
            "skills__load",
            "skills__read_file",
            "docs__picture",
            "docs__page",
            "web__search",
            "web__fail",
        ];
        assert_eq!(setup.offered(1), all);
        let second = setup.asked(1).to_string();
        assert!(second.contains("Use blue."), "{second}");
        assert!(second.contains("First load the skill"), "{second}");
        assert!(setup.asked(2).to_string().contains("Thin lines."));
        assert_eq!(docs.lock().calls.len(), 1);

        let results: Vec<_> = events
            .iter()
            .filter(|(name, _)| name == "tool_result")
            .map(|(_, data)| data)
            .collect();
        assert_eq!(results[1]["is_error"], true);
        let file = results[3]["files"][0]["id"].as_str().unwrap();
        assert_eq!(setup.file("ana", file).await.bytes().await.unwrap(), "<b>");

        // It stays loaded in later messages.
        setup.reply(said(format, "Ok."));
        setup.say("Thanks").await;
        assert_eq!(setup.offered(3), all);
        setup.reply(said(format, "Ok."));
        setup.send(json!({"again": true})).await;
        assert_eq!(setup.offered(4), all);
    }
}

#[tokio::test]
async fn an_answer_again_begins_without_the_skill() {
    let format = Format::Responses;
    let (setup, _docs) = setup(format).await;
    setup.reply(called(format, &[("skills__load", r#"{"name":"drawing"}"#)]));
    setup.reply(said(format, "Ok."));
    setup.say("Draw").await;
    setup.reply(said(format, "Ok."));
    setup.send(json!({"again": true})).await;
    assert_eq!(setup.offered(2), setup.offered(0));
}

#[tokio::test]
async fn a_pinned_skill_is_there_from_the_start() {
    for format in FORMATS {
        let (setup, _docs) = setup(format).await;
        let pins = ["drawing", "gone", "tone"].map(str::to_owned);
        let pinned = Change {
            skills: Some(&pins),
            ..Change::default()
        };
        setup.change(pinned).await;
        setup.reply(said(format, "Ok."));
        setup.say("Hi").await;
        let expected = ["skills__read_file", "docs__picture", "docs__page"];
        assert_eq!(setup.offered(0), [&expected[..], &WEB].concat());
        let asked = setup.asked(0);
        assert_eq!(asked[0]["role"], "system");
        let guide = asked[0]["content"].to_string();
        assert!(guide.contains("Use blue.") && guide.contains("Be brief."));
        assert_eq!(asked[1]["role"], "user");
        assert_eq!(asked.as_array().unwrap().len(), 2);
        // Only for the model.
        assert_eq!(setup.items().await[0], user_item("Hi"));

        // Without its tools, it would be of no use.
        let off = ["docs".to_owned()];
        let change = Change {
            tools_off: Some(&off),
            ..Change::default()
        };
        setup.change(change).await;
        setup.reply(said(format, "Ok."));
        setup.say("Hi").await;
        assert_eq!(setup.offered(1), WEB);
        let guide = setup.asked(1)[0]["content"].to_string();
        assert!(!guide.contains("Use blue.") && guide.contains("Be brief."));
    }
}

#[tokio::test]
async fn skills_can_be_switched_off() {
    let format = Format::Responses;
    let (setup, _docs) = setup(format).await;
    let off = ["skills".to_owned()];
    let change = Change {
        tools_off: Some(&off),
        ..Change::default()
    };
    setup.change(change).await;
    setup.reply(said(format, "Ok."));
    setup.say("Hi").await;
    let expected = ["docs__picture", "docs__page"];
    assert_eq!(setup.offered(0), [&expected[..], &WEB].concat());
}

#[tokio::test]
async fn lists_the_skills() {
    let (setup, docs) = setup(Format::Responses).await;
    assert_eq!(setup.get("nobody", "/api/skills").await.status(), 401);
    let list: Value = setup.get("ana", "/api/skills").await.json().await.unwrap();
    let usable = list["skills"].as_array().unwrap().iter();
    let usable: Vec<_> = usable
        .map(|skill| {
            (
                skill["name"].as_str().unwrap(),
                skill["usable"].as_bool().unwrap(),
            )
        })
        .collect();
    let expected = [
        ("docx", false),
        ("drawing", true),
        ("edit-docx", false),
        ("edit-pptx", false),
        ("edit-xlsx", false),
        ("pptx", false),
        ("read-docx", false),
        ("read-pptx", false),
        ("read-xlsx", false),
        ("tone", true),
        ("xlsx", false),
    ];
    assert_eq!(usable, expected);
    assert_eq!(list["skills"][1]["description"], "About drawing");
    let tools: Value = setup.get("ana", "/api/tools").await.json().await.unwrap();
    let server = tools["servers"].as_array().unwrap().last().unwrap();
    assert_eq!(server["name"], "skills");
    assert_eq!(server["tools"][0]["title"], "load");
    assert_eq!(docs.lock().calls, []);
}
