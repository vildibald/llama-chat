//! Backend of llama-chat. It serves the web page and is the only one that talks to llama-lb, so
//! API keys never reach the browser.

pub mod cli;
pub mod config;
pub mod crypto;
pub mod db;
mod healthcheck;
mod logging;
pub mod server;
mod web;
