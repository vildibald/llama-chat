//! Lists the tools of an MCP server and optionally calls one:
//!
//! `MCP_API_KEY=… cargo run --example list_and_call -- URL [TOOL [JSON_ARGUMENTS]]`

use std::env;

use anyhow::Context;
use http::{HeaderValue, header::AUTHORIZATION};
use mcp_client::{Client, Server};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut args = env::args().skip(1);
    let mut server = Server::new(args.next().context("the URL of the server is missing")?);
    if let Ok(key) = env::var("MCP_API_KEY") {
        let mut value = HeaderValue::try_from(format!("Bearer {key}"))?;
        value.set_sensitive(true);
        server.headers.insert(AUTHORIZATION, value);
    }

    let client = Client::connect(server).await?;
    for tool in client.tools().await? {
        println!("{}: {}", tool.name, tool.description.unwrap_or_default());
    }
    if let Some(tool) = args.next() {
        let arguments = args.next().unwrap_or_else(|| "{}".to_owned());
        let arguments = serde_json::from_str(&arguments).context("the arguments are no object")?;
        let result = client.call(tool, arguments).await?;
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    drop(client);
    Ok(())
}
