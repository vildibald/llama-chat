#![allow(
    clippy::significant_drop_tightening,
    reason = "connections that live until the end of their test hold up nothing"
)]

use std::time::Instant;

use serde_json::json;

use super::*;
use crate::testing::McpMock;

const PATIENCE: Duration = Duration::from_secs(10);

fn start(servers: &[(&str, &McpMock)]) -> McpTools {
    let config = servers.iter().map(|(name, mock)| {
        let name = (*name).to_owned();
        (name, mock.config.clone())
    });
    McpTools::start(&config.collect(), &CancellationToken::new()).unwrap()
}

/// `name: tools` for each server, or `name -` without a connection.
fn seen(tools: &McpTools) -> String {
    let servers = tools.servers().into_iter().map(|server| {
        let names: Vec<_> = server.tools.into_iter().map(|tool| tool.name).collect();
        if server.online {
            format!("{}: {}", server.name, names.join(" "))
        } else {
            format!("{} -", server.name)
        }
    });
    servers.collect::<Vec<_>>().join(", ")
}

async fn until(tools: &McpTools, expected: &str) {
    let begin = Instant::now();
    while seen(tools) != expected {
        assert!(
            begin.elapsed() < PATIENCE,
            "{} is not {expected}",
            seen(tools)
        );
        sleep(Duration::from_millis(5)).await;
    }
}

async fn call(tools: &McpTools, name: &str) -> (String, bool) {
    let output = tools.call(name, Map::new()).await;
    (output.text, output.is_error)
}

#[tokio::test]
async fn the_reader_of_documents_is_not_for_models() {
    let docs = McpMock::start(&["create", "read_attachment"]).await;
    let tools = start(&[("docs", &docs)]);
    assert!(!tools.has(documents::READER));
    until(&tools, "docs: docs__create").await;
    assert!(tools.has(documents::READER));
    let (text, is_error) = call(&tools, documents::READER).await;
    assert_eq!((text.as_str(), is_error), ("read_attachment ran", false));
}

#[test]
fn models_name_a_file_by_its_number() {
    let content = json!({"type": "object", "required": ["name", "content"]});
    let tool = |name: &str| Tool {
        name: name.into(),
        title: String::new(),
        description: String::new(),
        parameters: json!({"type": "object", "properties": {"file": content, "edits": {}}}),
    };
    for name in ["docs__edit_docx", "docs__read_xlsx"] {
        let with_file = documents::for_models(tool(name)).unwrap();
        assert_eq!(
            with_file.parameters["properties"]["file"]["type"],
            "integer"
        );
        assert_eq!(with_file.parameters["properties"]["edits"], json!({}));
    }
    let other = tool("docs__edit_pdf");
    assert_eq!(documents::for_models(other.clone()), Some(other));
    assert_eq!(documents::for_models(tool(documents::READER)), None);
}

#[tokio::test]
async fn two_servers_give_one_list() {
    let docs = McpMock::start(&["create", "a.b"]).await;
    let web = McpMock::start(&["create"]).await;
    let tools = start(&[("docs", &docs), ("web", &web)]);
    until(&tools, "docs: docs__create docs__a_b, web: web__create").await;
    let tool = tools.servers()[0].tools[1].clone();
    assert_eq!(
        (tool.title.as_str(), tool.description.as_str()),
        ("a.b", "does a.b")
    );
    let expected = json!({"type": "object", "properties": {"n": {"type": "integer"}}});
    assert_eq!(tool.parameters, expected);

    let arguments = Map::from_iter([("n".to_owned(), json!(1))]);
    let output = tools.call("docs__a_b", arguments).await;
    assert_eq!(output.text, "a.b ran");
    call(&tools, "web__create").await;
    assert_eq!(docs.lock().calls, [("a.b".to_owned(), json!({"n": 1}))]);
    assert_eq!(web.lock().calls, [("create".to_owned(), json!({}))]);
}

#[tokio::test]
async fn a_server_can_go_and_come_back() {
    let (docs, web) = (McpMock::start(&["a"]).await, McpMock::start(&["b"]).await);
    web.lock().is_down = true;
    let tools = start(&[("docs", &docs), ("web", &web)]);
    until(&tools, "docs: docs__a, web -").await;
    let (text, is_error) = call(&tools, "web__b").await;
    assert!(is_error && text.contains("cannot be reached"), "{text}");

    web.lock().is_down = false;
    until(&tools, "docs: docs__a, web: web__b").await;
    web.lock().tools.push("c");
    until(&tools, "docs: docs__a, web: web__b web__c").await;

    web.lock().is_down = true;
    let (text, is_error) = call(&tools, "web__b").await;
    assert!(is_error && !text.contains("http"), "{text}");
    until(&tools, "docs: docs__a, web -").await;
    assert_eq!(call(&tools, "docs__a").await, ("a ran".to_owned(), false));
    web.lock().is_down = false;
    until(&tools, "docs: docs__a, web: web__b web__c").await;
}

#[tokio::test]
async fn failed_calls_are_for_the_model_to_read() {
    let mock = McpMock::start(&["fail", "refuse", "sleep"]).await;
    let tools = start(&[("m", &mock)]);
    until(&tools, "m: m__fail m__refuse m__sleep").await;
    for (name, expected) in [
        ("m__fail", "it broke"),
        (
            "m__refuse",
            "The tool did not accept the call: n is missing",
        ),
        (
            "m__sleep",
            "The tool took longer than 1s and was cancelled.",
        ),
    ] {
        let expected = (expected.to_owned(), true);
        assert_eq!(call(&tools, name).await, expected);
    }
}

#[tokio::test]
async fn a_disabled_server_does_not_exist() {
    let mut mock = McpMock::start(&["a"]).await;
    mock.config.enabled = false;
    assert_eq!(start(&[("m", &mock)]).servers(), []);
}

#[test]
fn names_are_short_and_unique() {
    let long = "x".repeat(70);
    let names = ["a.b", "a/b", "plain", "plain", &long, &format!("{long}y")];
    let tools = names.map(|name| {
        let name = name.to_owned();
        model::Tool::new(name, "", Map::new())
    });
    let found = named("srv", tools.into());
    let names: Vec<_> = found.iter().map(|found| found.tool.name.as_str()).collect();
    assert_eq!(names.len(), 5, "{names:?}");
    assert!(names[0].starts_with("srv__a_b_") && names[1].starts_with("srv__a_b_"));
    assert_ne!(names[0], names[1]);
    assert_eq!(names[2], "srv__plain");
    assert_eq!((names[3].len(), names[4].len()), (64, 64));
    assert_ne!(names[3], names[4]);
    assert_eq!(found[1].original, "a/b");
}
