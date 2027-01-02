//! What the handlers share.

use std::{collections::HashSet, sync::Mutex as StdMutex};

use anyhow::Result;
use tokio::sync::Mutex;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

use crate::{
    auth::AppLogins, computers::Computers, config::Config, crypto::Keys, db::Db, llama_lb::LlamaLb,
    mcp::McpTools, oidc::Provider, skills::Skills, tools::Tools, web_search::Web,
};

pub struct App {
    pub db: Db,
    pub keys: Keys,
    pub llama_lb: LlamaLb,
    /// Unset: users log in with their password of llama-lb.
    pub oidc: Option<Provider>,
    /// The logins that the desktop app has not fetched yet.
    pub waiting_logins: AppLogins,
    pub session_secs: i64,
    /// In bytes, for pictures, videos and files of one user. Unset: no limit.
    storage_limit: Option<i64>,
    /// Held while the API key of a user is looked up or made, so that two logins at the same time
    /// do not make two.
    pub provisioning: Mutex<()>,
    pub tools: Box<dyn Tools>,
    /// The tools that only one user has.
    pub computers: Computers,
    pub skills: Skills,
    /// Whether models may note something about users and find earlier conversations.
    pub memory: bool,
    /// Searches the web and reads its pages. Unset: the operator has no search service.
    pub web: Option<Web>,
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
            waiting_logins: AppLogins::default(),
            session_secs: i64::from(config.security.session_hours) * 3600,
            storage_limit: match config.limits.storage_mb_per_user {
                0 => None,
                mb => Some(i64::from(mb) << 20),
            },
            provisioning: Mutex::default(),
            tools: Box::new(McpTools::start(&config.mcp_servers, &stop)?),
            computers: Computers::new(config),
            skills: Skills::load(&config.skills)?,
            memory: config.memory.enabled,
            web: Web::new(&config.web)?,
            answering: StdMutex::default(),
            answers: TaskTracker::new(),
            stop,
        })
    }

    /// Whether a user may not store more files. What is being made already is still stored, so the
    /// limit can be exceeded by that.
    pub async fn is_storage_full(&self, user: i64) -> Result<bool> {
        match self.storage_limit {
            None => Ok(false),
            Some(limit) => Ok(self.db.stored_bytes(user).await? >= limit),
        }
    }
}
