//! Backend of llama-chat. It serves the web page and is the only one that talks to llama-lb, so
//! API keys never reach the browser.

mod auth;
mod chat;
pub mod cli;
pub mod config;
mod conversations;
pub mod crypto;
pub mod db;
mod healthcheck;
mod keys;
mod llama_lb;
mod logging;
mod models;
mod oidc;
pub mod server;
mod sse;
mod state;
#[cfg(test)]
mod testing;
mod tools;
mod web;
