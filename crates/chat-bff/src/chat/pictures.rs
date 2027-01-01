//! What the model gets to know of the pictures and videos in a conversation. It names a picture by
//! its number, because small models make mistakes with ids.

use std::{collections::HashMap, fmt::Write as _};

use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::{EXTRA, is_from_user};
use crate::{
    db::{Db, FileInfo},
    documents::{self, Texts},
    media,
};

/// Together they have to fit into a request to llama-lb, which has 32 MB by default. base64 makes
/// them longer by a third.
const MAX_SEEN: usize = 10;
const MAX_BYTES: usize = 20 << 20;

/// The pictures that the model can look at, by their id, as URLs with the content.
pub type Seen = HashMap<String, String>;

/// The texts of all documents in a conversation.
pub async fn texts(db: &Db, user: i64, conversation: &str, items: &[Value]) -> Result<Texts> {
    if items
        .iter()
        .flat_map(files_of)
        .any(|file| file.chars.is_some())
    {
        db.texts(user, conversation).await
    } else {
        Ok(Texts::new())
    }
}

/// The documents of a conversation: those of the user, and the Office files of tools. The first one
/// is file 1.
pub fn documents(items: &[Value]) -> Vec<FileInfo> {
    let files = items.iter().flat_map(|item| {
        let is_made = item["type"] == "function_call_output";
        let is_document =
            move |file: &FileInfo| file.chars.is_some() || (is_made && documents::is_office(file));
        files_of(item).into_iter().filter(is_document)
    });
    files.collect()
}

pub fn files_of(item: &Value) -> Vec<FileInfo> {
    let files = item[EXTRA]["files"].as_array().into_iter().flatten();
    files
        .filter_map(|file| serde_json::from_value(file.clone()).ok())
        .collect()
}

/// The pictures of a conversation. The first one is picture 1.
pub fn all(items: &[Value]) -> Vec<FileInfo> {
    let mut all: Vec<FileInfo> = Vec::new();
    for file in items.iter().flat_map(files_of) {
        // The user can attach one again.
        if media::is_picture(&file.mime) && all.iter().all(|known| known.id != file.id) {
            all.push(file);
        }
    }
    all
}

/// Loads the newest pictures that the user has attached. The formats have no place for others.
pub async fn load(db: &Db, user: i64, items: &[Value]) -> Result<Seen> {
    let (mut seen, mut left) = (Seen::new(), MAX_BYTES);
    let items = items.iter().rev().filter(|item| is_from_user(item));
    let files = items.flat_map(files_of);
    for info in files.filter(|file| media::is_picture(&file.mime)) {
        if seen.contains_key(&info.id) {
            continue;
        }
        if seen.len() == MAX_SEEN || info.size > left {
            break;
        }
        if let Some(file) = db.file(user, &info.id).await? {
            left -= info.size;
            let url = format!(
                "data:{};base64,{}",
                file.mime,
                STANDARD.encode(file.content)
            );
            seen.insert(info.id, url);
        }
    }
    Ok(seen)
}

/// Replaces what only the web page understands with notes, pictures and the texts of documents.
pub fn explain(
    item: &mut Value,
    all: &[FileInfo],
    seen: &Seen,
    documents: &[FileInfo],
    texts: &Texts,
) {
    let Some(extra) = item.as_object_mut().and_then(|item| item.remove(EXTRA)) else {
        return;
    };
    let files = files_of(&json!({EXTRA: extra}));
    let number = |file: &FileInfo| all.iter().position(|known| known.id == file.id);
    let numbered = files
        .iter()
        .filter_map(|file| Some((number(file)? + 1, file)));
    if item["type"] == "function_call_output" {
        let mut output = item["output"].as_str().unwrap_or_default().to_owned();
        for (number, file) in numbered {
            let _ = write!(output, "\n[{:?} is picture {number}.]", file.name);
        }
        for file in &files {
            if let Some(at) = documents.iter().position(|known| known.id == file.id) {
                let _ = write!(output, "\n[{:?} is file {}.]", file.name, at + 1);
            }
        }
        item["output"] = output.into();
    } else if is_from_user(item) {
        let mut text = super::text_of(item);
        let mut pictures = Vec::new();
        for (number, file) in numbered {
            if !text.is_empty() {
                text.push_str(if pictures.is_empty() { "\n\n" } else { "\n" });
            }
            let url = seen.get(&file.id);
            let note = if url.is_some() {
                ""
            } else {
                " You cannot see it."
            };
            let _ = write!(text, "[The user has attached picture {number}.{note}]");
            pictures.push(url);
        }
        for document in documents::explain(&files, documents, texts) {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&document);
        }
        let pictures = pictures.into_iter().flatten();
        let pictures =
            pictures.map(|url| json!({"type": "input_image", "image_url": url, "detail": "auto"}));
        let text = json!({"type": "input_text", "text": text});
        item["content"] = std::iter::once(text).chain(pictures).collect();
    } else {
        let model = extra["model"].as_str().unwrap_or_default();
        let made: Vec<_> = numbered
            .map(|(number, _)| format!("picture {number}"))
            .collect();
        let made = if made.is_empty() {
            "a video".to_owned()
        } else {
            made.join(", ")
        };
        let note = format!("[The model {model} made {made} for this message.]");
        item["content"][0]["text"] = note.into();
    }
}
