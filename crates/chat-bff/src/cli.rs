//! The command line.

use std::{path::PathBuf, sync::Arc};

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::{
    config::{self, Config},
    db::Db,
    healthcheck, logging, server,
    skills::Skills,
    state::App,
    web_search::page,
};

#[derive(Parser)]
#[command(version, about)]
pub struct Cli {
    /// Path of the YAML config file
    #[arg(
        long,
        global = true,
        env = "LLAMA_CHAT_CONFIG",
        default_value = "config.yaml"
    )]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server
    Serve,
    /// Check that a server on this machine answers
    Healthcheck,
    /// Work with the configuration
    #[command(subcommand)]
    Config(ConfigCommand),
    /// Turn a web page from stdin into text. The server runs it, see docs/web.md
    #[command(name = page::COMMAND, hide = true)]
    ReadPage { url: String },
}

#[derive(Subcommand)]
enum ConfigCommand {
    /// Validate the config and print it with defaults filled in and secrets masked
    Check,
}

impl Cli {
    /// # Errors
    ///
    /// When the config is not usable or the command fails.
    pub async fn run(self) -> Result<()> {
        // It has no config.
        if let Command::ReadPage { url } = self.command {
            return page::main(&url);
        }
        let config = config::load(&self.config)?;
        match self.command {
            Command::Serve => serve(config).await,
            Command::Healthcheck => healthcheck::check(healthcheck::local(config.server.listen)),
            Command::Config(ConfigCommand::Check) => {
                Skills::load(&config.skills)?;
                print!("{}", serde_yaml_ng::to_string(&config)?);
                Ok(())
            }
            Command::ReadPage { url } => page::main(&url),
        }
    }
}

async fn serve(config: Config) -> Result<()> {
    logging::init(config.server.log_format);
    let db = Db::open(&config.database.path).await?;
    let result = async {
        let app = Arc::new(App::new(&config, db.clone())?);
        server::serve(config.server.listen, app).await
    }
    .await;
    db.close().await;
    result
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }
}
