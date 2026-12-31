//! Connects the MCP servers on this computer to llama-chat, see docs/computers.md.

mod files;
mod pair;
mod relay;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use crate::files::{Files, How};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The folder with the settings
    #[arg(long, global = true, env = "LLAMA_CHAT_CONNECT_DIR")]
    dir: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Connect this computer to your account, with the code that llama-chat shows
    Pair {
        /// The address of llama-chat, such as <https://chat.example.com>
        url: String,
        code: String,
        /// What this computer is called in llama-chat
        #[arg(long)]
        name: Option<String>,
    },
    /// Add an MCP server, for example: add blender -- uvx mcp-for-blender
    Add(Add),
    /// Start the MCP servers and offer their tools in llama-chat, until you press Ctrl+C
    Run,
}

#[derive(Args)]
struct Add {
    /// What it is called in llama-chat
    name: String,
    /// The address of a server that runs already, in place of a command
    #[arg(long, conflicts_with_all = ["env", "command"], required_unless_present = "command")]
    url: Option<String>,
    /// A variable for the command. Can be repeated
    #[arg(long, value_name = "NAME=VALUE")]
    env: Vec<String>,
    /// The command that starts the server
    #[arg(last = true)]
    command: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let dir = match cli.dir {
        Some(dir) => dir,
        None => dirs::config_dir()
            .context("this system has no folder for settings, choose one with --dir")?
            .join("llama-chat-connect"),
    };
    let files = Files::new(dir);
    match cli.command {
        Command::Pair { url, code, name } => {
            let login = pair::pair(&url, &code, name).await?;
            files.save_login(&login)?;
            println!("Connected as {:?}.", login.name);
            println!("Add a server with `add`, and start with `run`.");
        }
        Command::Add(add) => {
            let how = match (add.url, add.command.split_first()) {
                (Some(url), _) => How::address(url),
                (None, Some((command, arguments))) => {
                    How::command(command, arguments, variables(&add.env)?)
                }
                (None, None) => bail!("the command is missing"),
            };
            let name = files.add(&add.name, &how)?;
            println!("Added {name:?} to {}.", files.servers_path().display());
        }
        Command::Run => {
            let login = files.login()?;
            relay::run(login, files.servers()?).await?;
        }
    }
    Ok(())
}

fn variables(all: &[String]) -> Result<Vec<(String, String)>> {
    let split = |one: &String| {
        let (name, value) = one
            .split_once('=')
            .with_context(|| format!("{one:?} is not NAME=VALUE"))?;
        Ok((name.to_owned(), value.to_owned()))
    };
    all.iter().map(split).collect()
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_server_is_a_command_or_an_address() {
        let parse = |line: &str| Cli::try_parse_from(line.split(' '));
        for right in [
            "x add blender -- uvx mcp-for-blender --port 1",
            "x add blender --env A=b=c -- uvx mcp-for-blender",
            "x add blender --url http://localhost:1/mcp",
        ] {
            assert!(parse(right).is_ok(), "{right}");
        }
        for wrong in [
            "x add blender",
            "x add blender --url http://localhost:1/mcp -- uvx",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        let split = variables(&["A=b=c".into()]).unwrap();
        assert_eq!(split, [("A".to_owned(), "b=c".to_owned())]);
        assert!(variables(&["A".into()]).is_err());
    }
}
