use clap::Parser;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    chat_bff::cli::Cli::parse().run().await
}
