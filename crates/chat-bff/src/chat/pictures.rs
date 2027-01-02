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
    tools::File,
};

/// Together they have to fit into a request to llama-lb, which has 32 MB by default. base64 makes
/// them longer by a third.
const MAX_SEEN: usize = 10;
const MAX_BYTES: usize = 20 << 20;
/// How many screenshots the model sees at least, if there are so many. At most, it is almost twice
/// as many.
const MIN_SCREENS: usize = 3;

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
            seen.insert(info.id, data_url(&file));
        }
    }
    Ok(seen)
}

/// Loads the newest pictures of the desktops that the model controls, and forgets the others.
pub async fn update_screens(db: &Db, user: i64, items: &[Value], seen: &mut Seen) -> Result<()> {
    let screens = items.iter().filter(|item| is_screen(item));
    let screens: Vec<_> = screens
        .flat_map(files_of)
        .filter(|file| media::is_picture(&file.mime))
        .collect();
    // Some at a time, because the engine reads everything after the first change again.
    let old = screens.len().saturating_sub(MIN_SCREENS) / MIN_SCREENS * MIN_SCREENS;
    for (at, info) in screens.iter().enumerate() {
        if at < old {
            seen.remove(&info.id);
        } else if !seen.contains_key(&info.id)
            && let Some(file) = db.file(user, &info.id).await?
        {
            seen.insert(info.id.clone(), data_url(&file));
        }
    }
    Ok(())
}

/// Whether it is the result of a tool that controls a desktop.
fn is_screen(item: &Value) -> bool {
    item["type"] == "function_call_output" && item[EXTRA]["seen"] == true
}

fn data_url(file: &File) -> String {
    format!(
        "data:{};base64,{}",
        file.mime,
        STANDARD.encode(&file.content)
    )
}

/// Replaces what only the web page understands with notes, pictures and the texts of documents.
pub fn explain(
    item: &mut Value,
    all: &[FileInfo],
    seen: &Seen,
    documents: &[FileInfo],
    texts: &Texts,
) {
    let is_screen = is_screen(item);
    let Some(extra) = item.as_object_mut().and_then(|item| item.remove(EXTRA)) else {
        return;
    };
    let files = files_of(&json!({EXTRA: extra}));
    let number = |file: &FileInfo| all.iter().position(|known| known.id == file.id);
    let numbered = files
        .iter()
        .filter_map(|file| Some((number(file)? + 1, file)));
    if is_screen {
        let text = item["output"].as_str().unwrap_or_default();
        let shown: Vec<_> = files.iter().filter_map(|file| seen.get(&file.id)).collect();
        if files.len() > shown.len() {
            let note = "[You cannot see the screenshot of this step any more.]";
            item["output"] = format!("{text}\n{note}").trim_start().into();
        } else if !shown.is_empty() {
            item["output"] = with_pictures(text, shown);
        }
    } else if item["type"] == "function_call_output" {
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
        item["content"] = with_pictures(&text, pictures.into_iter().flatten());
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

fn with_pictures<'a>(text: &str, urls: impl IntoIterator<Item = &'a String>) -> Value {
    let text = json!({"type": "input_text", "text": text});
    let pictures = urls.into_iter();
    let pictures =
        pictures.map(|url| json!({"type": "input_image", "image_url": url, "detail": "auto"}));
    std::iter::once(text).chain(pictures).collect()
}
