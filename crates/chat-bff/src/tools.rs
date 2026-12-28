//! What the model can call. There are no tools yet: MCP servers will provide them.

use std::pin::Pin;

use serde_json::{Map, Value};

#[derive(Debug, Clone)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// The JSON schema of the arguments.
    pub parameters: Value,
}

/// What the model gets to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    pub is_error: bool,
}

impl Output {
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            is_error: true,
        }
    }
}

pub type Call<'a> = Pin<Box<dyn Future<Output = Output> + Send + 'a>>;

pub trait Tools: Send + Sync {
    fn list(&self) -> Vec<Tool>;

    /// Runs one of the listed tools. Dropping the future cancels it.
    fn call<'a>(&'a self, name: &'a str, arguments: Map<String, Value>) -> Call<'a>;
}

pub struct NoTools;

impl Tools for NoTools {
    fn list(&self) -> Vec<Tool> {
        Vec::new()
    }

    fn call<'a>(&'a self, name: &'a str, _: Map<String, Value>) -> Call<'a> {
        Box::pin(async move { Output::error(format!("there is no tool {name:?}")) })
    }
}
