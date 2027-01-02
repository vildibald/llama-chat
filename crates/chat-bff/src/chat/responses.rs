//! `POST /v1/responses`.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{End, Piece, Reader, call_item, text_item};
use crate::tools::Tool;

pub const PATH: &str = "/v1/responses";

pub fn body(model: &str, effort: Option<&str>, history: &[Value], tools: &[Tool]) -> Value {
    let mut body = json!({"model": model, "input": history, "stream": true, "store": false});
    if let Some(effort) = effort {
        body["reasoning"] = json!({"effort": effort});
    }
    if !tools.is_empty() {
        let tools = tools.iter().map(|tool| {
            json!({
                "type": "function", "name": tool.name, "description": tool.description,
                "parameters": tool.parameters, "strict": false,
            })
        });
        body["tools"] = tools.collect();
    }
    body
}

#[derive(Default)]
pub struct Responses {
    /// By their position in the answer.
    items: BTreeMap<u64, Partial>,
    /// The items of the finished answer, which count more than what was collected.
    output: Vec<Value>,
    end: Option<End>,
}

#[derive(Default)]
struct Partial {
    reasoning: String,
    text: String,
    done: Option<Value>,
}

impl Reader for Responses {
    fn read(&mut self, event: &Value) -> Result<Vec<Piece>, String> {
        let position = event["output_index"].as_u64().unwrap_or_default();
        let delta = || event["delta"].as_str().unwrap_or_default().to_owned();
        match event["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" | "response.refusal.delta" => {
                let delta = delta();
                self.items.entry(position).or_default().text += &delta;
                return Ok(vec![Piece::Text(delta)]);
            }
            "response.reasoning_text.delta" | "response.reasoning_summary_text.delta" => {
                let delta = delta();
                self.items.entry(position).or_default().reasoning += &delta;
                return Ok(vec![Piece::Reasoning(delta)]);
            }
            "response.output_item.done" => {
                self.items.entry(position).or_default().done = Some(event["item"].clone());
            }
            kind @ ("response.completed" | "response.incomplete") => {
                if let Some(output) = event["response"]["output"].as_array() {
                    self.output.clone_from(output);
                }
                self.end = Some(if kind == "response.completed" {
                    End::Finished
                } else {
                    End::CutOff
                });
            }
            "response.failed" => return Err(message(&event["response"]["error"])),
            "error" => {
                let is_nested = event["error"].is_object();
                return Err(message(if is_nested { &event["error"] } else { event }));
            }
            _ => {}
        }
        Ok(Vec::new())
    }

    fn end(&self) -> Option<End> {
        self.end
    }

    fn items(&self) -> Vec<Value> {
        if !self.output.is_empty() {
            return self.output.iter().filter_map(as_input).collect();
        }
        let mut items = Vec::new();
        for partial in self.items.values() {
            if let Some(done) = &partial.done {
                items.extend(as_input(done));
                continue;
            }
            if !partial.reasoning.is_empty() {
                items.push(super::reasoning_item(&partial.reasoning));
            }
            if !partial.text.is_empty() {
                items.push(text_item(&partial.text));
            }
        }
        items
    }
}

fn message(error: &Value) -> String {
    error["message"].as_str().unwrap_or_default().to_owned()
}

/// An item of an answer as it is stored and sent back. The ids are left out, because nobody keeps
/// what they stand for.
fn as_input(item: &Value) -> Option<Value> {
    let parts = |field: &str| item[field].as_array().cloned().unwrap_or_default();
    match item["type"].as_str()? {
        "message" => {
            let parts = parts("content");
            // A refusal is shown like any other text.
            let texts = parts
                .iter()
                .filter_map(|part| part["text"].as_str().or_else(|| part["refusal"].as_str()));
            let text: String = texts.collect();
            (!text.is_empty()).then(|| text_item(&text))
        }
        "reasoning" => {
            let mut kept = Map::new();
            kept.insert("type".into(), "reasoning".into());
            kept.insert("summary".into(), parts("summary").into());
            kept.insert("content".into(), parts("content").into());
            if let Some(sealed) = item["encrypted_content"].as_str().filter(|s| !s.is_empty()) {
                kept.insert("encrypted_content".into(), sealed.into());
            }
            Some(kept.into())
        }
        "function_call" => Some(call_item(
            item["call_id"].as_str()?,
            item["name"].as_str()?,
            item["arguments"].as_str().unwrap_or_default(),
        )),
        other => {
            tracing::debug!("an item of the type {other:?} is not kept");
            None
        }
    }
}
