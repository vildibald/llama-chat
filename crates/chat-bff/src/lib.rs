//! Backend of llama-chat. It serves the web page and is the only one that talks to llama-lb, so
//! API keys never reach the browser.

mod announcements;
mod auth;
mod chat;
pub mod cli;
mod computers;
pub mod config;
mod conversations;
pub mod crypto;
pub mod db;
mod documents;
mod events;
mod files;
mod healthcheck;
mod keys;
mod llama_lb;
mod logging;
mod mcp;
mod media;
mod memory;
mod models;
mod oidc;
mod pictures;
mod preferred;
pub mod server;
mod skills;
mod sse;
mod state;
#[cfg(test)]
mod testing;
mod tools;
mod web;
mod web_search;
