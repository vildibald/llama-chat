//! What the handlers share.

use std::{collections::HashSet, sync::Mutex as StdMutex};

use anyhow::Result;
use tokio::sync::Mutex;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    config::Config, crypto::Keys, db::Db, llama_lb::LlamaLb, mcp::McpTools, oidc::Provider,
    tools::Tools,
};

pub struct App {
    pub db: Db,
    pub keys: Keys,
    pub llama_lb: LlamaLb,
    /// Unset: users log in with their password of llama-lb.
    pub oidc: Option<Provider>,
    pub session_secs: i64,
    /// Held while the API key of a user is looked up or made, so that two logins at the same time
    /// do not make two.
    pub provisioning: Mutex<()>,
    pub tools: Box<dyn Tools>,
    /// The conversations that are getting an answer.
    pub answering: StdMutex<HashSet<String>>,
    /// The running answers, which go on after the browser has left to save what they have, and the
    /// tasks that follow videos.
    pub answers: TaskTracker,
    /// Ends the running answers when the server stops.
    pub stop: CancellationToken,
}

impl App {
    /// Needs a runtime, because it begins to connect to the MCP servers.
    pub fn new(config: &Config, db: Db) -> Result<Self> {
        let stop = CancellationToken::new();
        Ok(Self {
            db,
            keys: Keys::derive(&config.security.secret)?,
            llama_lb: LlamaLb::new(&config.llama_lb.url)?,
            oidc: Provider::from_config(config)?,
            session_secs: i64::from(config.security.session_hours) * 3600,
            provisioning: Mutex::default(),
            tools: Box::new(McpTools::start(&config.mcp_servers, &stop)?),
            answering: StdMutex::default(),
            answers: TaskTracker::new(),
            stop,
        })
    }
}
