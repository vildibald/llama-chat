//! The client against the real server for Office documents, `services/chat-docs`.

#![allow(
    clippy::significant_drop_tightening,
    reason = "a client that lives until the end of its test holds up nothing"
)]

use std::{
    net::{Ipv4Addr, TcpListener},
    path::Path,
    time::Duration,
};

use http::{HeaderValue, header::AUTHORIZATION};
use mcp_client::{Client, Server, model::ResourceContents};
use serde_json::{from_str, from_value, json};
use tokio::{
    process::Command,
    time::{Instant, sleep},
};

const PATIENCE: Duration = Duration::from_secs(20);

#[tokio::test]
#[ignore = "needs the Python environment that `make test` installs"]
async fn makes_a_file_of_each_kind() -> anyhow::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../services/chat-docs");
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?
        .local_addr()?
        .port();
    let _process = Command::new(folder.join(".venv/bin/python"))
        .args(["-m", "chat_docs"])
        .current_dir(&folder)
        .env("CHAT_DOCS_KEY", "secret")
        .env("CHAT_DOCS_LISTEN", format!("127.0.0.1:{port}"))
        .kill_on_drop(true)
        .spawn()?;

    let mut server = Server::new(format!("http://127.0.0.1:{port}/mcp"));
    server
        .headers
        .insert(AUTHORIZATION, HeaderValue::from_static("Bearer secret"));
    let start = Instant::now();
    let client = loop {
        match Client::connect(server.clone()).await {
            Ok(client) => break client,
            Err(error) if start.elapsed() > PATIENCE => return Err(error.into()),
            Err(_) => sleep(Duration::from_millis(100)).await,
        }
    };

    let names: Vec<_> = client.tools().await?.into_iter().map(|t| t.name).collect();
    assert_eq!(
        names,
        [
            "create_xlsx",
            "create_docx",
            "create_pptx",
            "edit_xlsx",
            "edit_docx",
            "edit_pptx",
            "read_xlsx",
            "read_docx",
            "read_pptx",
            "read_attachment"
        ]
    );
    for kind in ["xlsx", "docx", "pptx"] {
        let sample = std::fs::read_to_string(folder.join(format!("samples/{kind}.json")))?;
        let result = client
            .call(&format!("create_{kind}"), from_str(&sample)?)
            .await?;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        let outline = result.content[0].as_text().expect("an outline");
        assert!(outline.text.starts_with("Made "), "{}", outline.text);
        let file = result.content[1].as_resource().expect("a file");
        let ResourceContents::BlobResourceContents { uri, blob, .. } = &file.resource else {
            panic!("not binary: {file:?}");
        };
        assert!(uri.ends_with(kind), "{uri}");
        // The start of every zip archive.
        assert!(blob.starts_with("UEsD"), "{kind}");

        let edit = match kind {
            "xlsx" => json!({"type": "rename_sheet", "sheet": "Predaj", "new_name": "Sales"}),
            "docx" => {
                json!({"type": "insert_blocks", "after": null, "blocks": [{"type": "paragraph", "text": "New"}]})
            }
            _ => json!({"type": "delete_slide", "deleted_slide": 2}),
        };
        let file = json!({"name": format!("a.{kind}"), "content": blob});
        let arguments = json!({"file": file});
        let result = client
            .call(&format!("read_{kind}"), from_value(arguments)?)
            .await?;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        assert!(result.content[0].as_text().is_some());
        let arguments = json!({"file": file, "edits": [edit]});
        let result = client
            .call(&format!("edit_{kind}"), from_value(arguments)?)
            .await?;
        assert_ne!(result.is_error, Some(true), "{result:?}");
        let outline = result.content[0].as_text().expect("an outline");
        assert!(outline.text.starts_with("Changed "), "{}", outline.text);
        assert!(result.content[1].as_resource().is_some());
    }
    Ok(())
}
