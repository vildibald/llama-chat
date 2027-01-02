//! `POST /v1/chat/completions`, for models without the Responses API.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{End, Piece, Reader, call_item, reasoning_item, text_in, text_item};
use crate::{db::random_id, tools::Tool};

pub const PATH: &str = "/v1/chat/completions";

pub fn body(model: &str, effort: Option<&str>, history: &[Value], tools: &[Tool]) -> Value {
    let mut body = json!({"model": model, "messages": messages(history), "stream": true});
    if let Some(effort) = effort {
        body["reasoning_effort"] = effort.into();
    }
    if !tools.is_empty() {
        let tools = tools.iter().map(|tool| {
            json!({"type": "function", "function": {
                "name": tool.name, "description": tool.description, "parameters": tool.parameters,
            }})
        });
        body["tools"] = tools.collect();
    }
    body
}

fn messages(history: &[Value]) -> Vec<Value> {
    let mut messages: Vec<Value> = Vec::new();
    for item in history {
        match item["type"].as_str().unwrap_or_default() {
            "message" => {
                messages.push(json!({"role": item["role"], "content": content(&item["content"])}));
            }
            "function_call" => {
                // All calls of one answer belong into one message, together with its text.
                if messages
                    .last()
                    .is_none_or(|last| last["role"] != "assistant")
                {
                    messages.push(json!({"role": "assistant", "content": null}));
                }
                let Some(message) = messages.last_mut() else {
                    continue;
                };
                if message["tool_calls"].is_null() {
                    message["tool_calls"] = json!([]);
                }
                if let Some(calls) = message["tool_calls"].as_array_mut() {
                    calls.push(
                        json!({"id": item["call_id"], "type": "function", "function": {
                            "name": item["name"], "arguments": item["arguments"],
                        }}),
                    );
                }
            }
            "function_call_output" => messages.push(json!({
                "role": "tool", "tool_call_id": item["call_id"], "content": content(&item["output"]),
            })),
            // There is no common field for reasoning.
            _ => {}
        }
    }
    messages
}

/// Only text, unless there are pictures: some engines know nothing else.
fn content(content: &Value) -> Value {
    let Some(parts) = content.as_array() else {
        return content.clone();
    };
    let text = text_in(content);
    let parts = parts.iter();
    let pictures = parts.filter(|part| part["type"] == "input_image");
    let pictures: Vec<_> = pictures
        .map(|part| json!({"type": "image_url", "image_url": {"url": part["image_url"]}}))
        .collect();
    if pictures.is_empty() {
        return text.into();
    }
    let text = json!({"type": "text", "text": text});
    std::iter::once(text).chain(pictures).collect()
}

#[derive(Default)]
pub struct Completions {
    reasoning: String,
    text: String,
    /// By their position in the answer.
    calls: BTreeMap<u64, Call>,
    end: Option<End>,
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    arguments: String,
}

impl Reader for Completions {
    fn read(&mut self, chunk: &Value) -> Result<Vec<Piece>, String> {
        let error = &chunk["error"];
        if !error.is_null() {
            let message = error["message"].as_str().or_else(|| error.as_str());
            return Err(message.unwrap_or_default().to_owned());
        }
        let choice = &chunk["choices"][0];
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.end = Some(if reason == "length" {
                End::CutOff
            } else {
                End::Finished
            });
        }
        let delta = &choice["delta"];
        for (position, call) in (0..).zip(delta["tool_calls"].as_array().into_iter().flatten()) {
            let known = self.calls.entry(call["index"].as_u64().unwrap_or(position));
            let known = known.or_default();
            let field = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            // Some engines repeat the id and the name in every piece.
            if known.id.is_empty() {
                known.id = field(&call["id"]);
            }
            if known.name.is_empty() {
                known.name = field(&call["function"]["name"]);
            }
            known.arguments += &field(&call["function"]["arguments"]);
        }
        let piece = |name: &str| delta[name].as_str().filter(|text| !text.is_empty());
        let mut pieces = Vec::new();
        // vLLM and OpenRouter have the shorter name, and some send both.
        if let Some(text) = piece("reasoning_content").or_else(|| piece("reasoning")) {
            self.reasoning += text;
            pieces.push(Piece::Reasoning(text.to_owned()));
        }
        if let Some(text) = piece("content") {
            self.text += text;
            pieces.push(Piece::Text(text.to_owned()));
        }
        Ok(pieces)
    }

    fn end(&self) -> Option<End> {
        self.end
    }

    fn items(&self) -> Vec<Value> {
        let mut items = Vec::new();
        if !self.reasoning.is_empty() {
            items.push(reasoning_item(&self.reasoning));
        }
        if !self.text.is_empty() {
            items.push(text_item(&self.text));
        }
        items.extend(self.calls.values().map(|call| {
            // The result needs an id to refer to.
            let made = call.id.is_empty().then(|| format!("call_{}", random_id()));
            let id = made.as_ref().unwrap_or(&call.id);
            call_item(id, &call.name, &call.arguments)
        }));
        items
    }
}
