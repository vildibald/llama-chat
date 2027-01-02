use std::{fs, path::Path};

use tempfile::TempDir;

use super::*;
use crate::config;

const GOOD: &str = "---\nname: tone\ndescription: How we write\n---\nBe brief.\n";

fn write(folder: &Path, path: &str, content: impl AsRef<[u8]>) {
    let path = folder.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn config(folder: &TempDir, built_in: bool) -> config::Skills {
    config::Skills {
        path: Some(folder.path().into()),
        built_in,
    }
}

fn tool(name: &str) -> Tool {
    Tool {
        name: name.into(),
        title: String::new(),
        description: String::new(),
        parameters: Value::Null,
    }
}

fn names(tools: &[Tool]) -> Vec<&str> {
    tools.iter().map(|tool| tool.name.as_str()).collect()
}

#[test]
fn the_built_in_skills_are_valid() {
    let skills = Skills::load(&config::Skills::default()).unwrap();
    for kind in ["docx", "pptx", "xlsx"] {
        assert_eq!(skills.0[kind].tools, [format!("docs__create_{kind}")]);
        let edit = &skills.0[&format!("edit-{kind}")];
        assert_eq!(
            edit.tools,
            [format!("docs__edit_{kind}"), format!("docs__read_{kind}")]
        );
        let read = &skills.0[&format!("read-{kind}")];
        assert_eq!(read.tools, [format!("docs__read_{kind}")]);
    }
    let none = config::Skills {
        built_in: false,
        ..config::Skills::default()
    };
    assert!(Skills::load(&none).unwrap().0.is_empty());
}

#[test]
fn reads_a_folder() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    // With what skills from elsewhere have, and with the line ends of Windows.
    let long = "\u{feff}---\r\nname: report\r\ndescription: >\r\n  Our\r\n  reports\r\nlicense: MIT\r\n\
                allowed-tools: Read Bash\r\nversion: 2\r\nmetadata:\r\n  version: 1.0\r\n  \
                llama-chat-tools: docs__a  docs__b\r\n---\r\n\r\n# Report\r\n---\r\nText\r\n";
    write(path, "report/SKILL.md", long);
    write(path, "report/references/style.md", "Blue.");
    write(path, "report/assets/logo.png", b"\x89PNG\xff");
    write(path, "report/large.txt", "x".repeat(100_001));
    write(path, "report/.git/config", "hidden");
    write(path, "xlsx/SKILL.md", GOOD.replace("tone", "xlsx"));
    write(path, "README.md", "not a skill");
    write(path, ".hidden/x", "");
    let skills = Skills::load(&config(&folder, true)).unwrap();
    let all: Vec<_> = skills.0.keys().map(String::as_str).collect();
    let edit = ["edit-docx", "edit-pptx", "edit-xlsx"];
    let read = ["read-docx", "read-pptx", "read-xlsx"];
    assert_eq!(
        all,
        [
            &["docx"],
            &edit[..],
            &["pptx"],
            &read[..],
            &["report", "xlsx"]
        ]
        .concat()
    );
    // It replaces the built-in one.
    assert_eq!(skills.0["xlsx"].instructions, "Be brief.");
    let report = &skills.0["report"];
    assert_eq!(report.description, "Our reports");
    assert_eq!(report.instructions, "# Report\n---\nText");
    assert_eq!(report.tools, ["docs__a", "docs__b"]);
    let files: Vec<_> = report.files.iter().collect();
    assert_eq!(files, [(&"references/style.md".into(), &"Blue.".into())]);
}

#[test]
fn names_every_problem() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let front = |text: &str| format!("---\n{text}\n---\nText");
    let long = "x".repeat(1025);
    let cases = [
        ("no-file", String::new(), "there is no SKILL.md"),
        ("no-front", "Text".into(), "must begin with name"),
        (
            "no-end",
            "---\nname: no-end\n".into(),
            "must begin with name",
        ),
        (
            "no-text",
            GOOD.replace("tone", "no-text").replace("Be brief.", ""),
            "no instructions",
        ),
        ("no-name", front("description: x"), "missing field `name`"),
        (
            "no-description",
            front("name: no-description"),
            "missing field `description`",
        ),
        (
            "empty",
            front("name: empty\ndescription: ''"),
            "description: needs 1 to 1024",
        ),
        (
            "long",
            front(&format!("name: long\ndescription: {long}")),
            "description: needs 1 to 1024",
        ),
        (
            "other",
            GOOD.into(),
            "name: \"tone\" must be the name of the folder",
        ),
        (
            "Bad_Name",
            front("name: Bad_Name\ndescription: x"),
            "a-z, 0-9",
        ),
        ("a--b", front("name: a--b\ndescription: x"), "a-z, 0-9"),
        (
            "tools",
            front("name: tools\ndescription: x\nmetadata: {llama-chat-tools: [a]}"),
            "metadata.llama-chat-tools: must be a text",
        ),
        (
            "huge",
            GOOD.replace("tone", "huge") + &"x".repeat(100_000),
            "larger than 100 KB",
        ),
    ];
    for (name, content, _) in &cases {
        let file = if content.is_empty() {
            "other.md"
        } else {
            "SKILL.md"
        };
        write(path, &format!("{name}/{file}"), content);
    }
    let error = format!("{:#}", Skills::load(&config(&folder, true)).unwrap_err());
    for (name, _, problem) in cases {
        let line = error
            .lines()
            .find(|line| line.trim().starts_with(&format!("{name}: ")));
        let line = line.unwrap_or_else(|| panic!("nothing about {name}: {error}"));
        assert!(line.contains(problem), "{line}");
    }

    let gone = config::Skills {
        path: Some(path.join("gone")),
        built_in: true,
    };
    let error = format!("{:#}", Skills::load(&gone).unwrap_err());
    assert!(error.starts_with("skills.path: reading"), "{error}");
}

#[test]
fn offers_a_tool_with_its_skill() {
    let skills = Skills::load(&config::Skills::default()).unwrap();
    let on = || {
        ["docs__create_xlsx", "docs__create_docx", "web__search"]
            .map(tool)
            .to_vec()
    };
    let call = |name: &str, arguments: &str| json!({"type": "function_call", "name": name, "arguments": arguments});

    let offer = skills.offer(on(), &[], &[], &[]);
    assert_eq!(names(&offer.tools), [LOAD, "web__search"]);
    // The tool for presentations is not there.
    let choice = &offer.tools[0].parameters["properties"]["name"]["enum"];
    assert_eq!(*choice, json!(["docx", "xlsx"]));
    let refusal = offer.refusal("docs__create_xlsx").unwrap();
    assert!(refusal.contains("load the skill \"xlsx\""), "{refusal}");
    let refusal = offer.refusal("docs__create_pptx").unwrap();
    assert!(refusal.contains("There is no tool"), "{refusal}");
    assert_eq!(offer.refusal("web__search"), None);

    // Loaded, or used before there were skills.
    for item in [
        call(LOAD, r#"{"name":"xlsx"}"#),
        call("docs__create_xlsx", "{}"),
    ] {
        let loaded = skills.offer(on(), &[], &[], &[item]);
        assert_eq!(
            names(&loaded.tools),
            [LOAD, "docs__create_xlsx", "web__search"]
        );
        // The same as before, so that the engine does not read everything again for each skill.
        assert_eq!(loaded.tools[0], offer.tools[0]);
    }

    let pins = ["xlsx".to_owned(), "gone".to_owned()];
    let pinned = skills.offer(on(), &[], &pins, &[]);
    assert_eq!(
        names(&pinned.tools),
        [LOAD, "docs__create_xlsx", "web__search"]
    );
    let choice = &pinned.tools[0].parameters["properties"]["name"]["enum"];
    assert_eq!(*choice, json!(["docx"]));
    let guide = skills.pinned(&on(), &pins).unwrap();
    assert!(guide.contains("<skill name=\"xlsx\">"), "{guide}");
    assert_eq!(skills.pinned(&[tool("web__search")], &pins), None);

    // Without skills, the model gets everything at once.
    for off in [SERVER, LOAD] {
        let offer = skills.offer(on(), &[off.to_owned()], &[], &[]);
        assert_eq!(offer.tools, on());
    }
    assert_eq!(skills.offer(Vec::new(), &[], &[], &[]).tools, []);
    assert_eq!(skills.server(&[]), None);
}

#[test]
fn reads_only_files_of_the_skill() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "tone/SKILL.md", GOOD);
    write(folder.path(), "tone/a/b.md", "Blue.");
    write(folder.path(), "secret.md", "secret");
    let skills = Skills::load(&config(&folder, false)).unwrap();
    let call = |tool: &str, arguments: Value| skills.call(tool, arguments.as_object().unwrap());
    let loaded = call(LOAD, json!({"name": "tone"}));
    assert_eq!(
        loaded.text,
        "<skill name=\"tone\">\nBe brief.\n\nFiles to read with skills__read_file: a/b.md.\n</skill>"
    );
    for path in ["a/b.md", "./a/b.md"] {
        let read = call(READ_FILE, json!({"name": "tone", "path": path}));
        assert_eq!((read.text.as_str(), read.is_error), ("Blue.", false));
    }
    for path in ["../secret.md", "/etc/passwd", "a", ""] {
        let read = call(READ_FILE, json!({"name": "tone", "path": path}));
        assert!(
            read.is_error && read.text.contains("a/b.md"),
            "{}",
            read.text
        );
    }
    let unknown = call(LOAD, json!({"name": "nope"}));
    assert!(unknown.is_error && unknown.text.contains("tone"));
    assert!(call(LOAD, json!({})).is_error);
}
