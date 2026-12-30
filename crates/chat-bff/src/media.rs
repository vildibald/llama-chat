//! Pictures and videos that models make, see docs/media.md.

pub mod jobs;
pub mod tools;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    config::Secret,
    llama_lb::{AskError, LlamaLb, read_up_to},
    tools::File,
};

/// The name of the built-in tools in the list of servers.
pub const SERVER: &str = "media";
/// How many pictures a message can have, and how many a model makes at once.
pub const MAX_PICTURES: usize = 4;
const MAX_SECONDS: u32 = 60;
/// Upscaled pictures can have 100 MB, and base64 makes them longer.
const MAX_ANSWER: usize = 512 << 20;

/// What a model can do. The web page gets the same names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ability {
    Chat,
    /// A chat model that can look at pictures.
    See,
    MakeImage,
    EditImage,
    /// It also takes a mask, which tells what to change.
    Mask,
    MakeVideo,
}

/// What a model in the list of llama-lb can do.
pub fn abilities(model: &Value) -> Vec<Ability> {
    let has = |field: &str, kind: &str| {
        let kinds = model[field].as_array();
        kinds.is_some_and(|kinds| kinds.iter().any(|found| found == kind))
    };
    // Engines that do not describe their models count as capable.
    let known = model["capabilities"].as_object();
    let can = |name: &str| known.is_none_or(|known| known.get(name) == Some(&json!(true)));
    let output = |kind: &str| has("output_modalities", kind);
    // Older versions of llama-lb do not tell the output.
    let is_chat = model["output_modalities"].is_null() || output("text");
    let makes_video = output("video") && can("video_generation");
    // llama-lb takes frames out of a short video.
    let makes_stills = output("video")
        && (makes_video
            || known.is_some_and(|k| k.get("image_from_video").is_some_and(|v| v == true)));
    let edits = if known.is_some() {
        can("image_edit")
    } else {
        has("input_modalities", "image") && !output("video")
    };
    // Without it, a mask would do nothing, or be an error.
    let takes_mask = known.is_some_and(|known| known.get("mask") == Some(&json!(true)));
    let all = [
        (is_chat, Ability::Chat),
        (is_chat && has("input_modalities", "image"), Ability::See),
        (
            output("image") && (can("image_generation") || makes_stills),
            Ability::MakeImage,
        ),
        (output("image") && edits, Ability::EditImage),
        (output("image") && edits && takes_mask, Ability::Mask),
        (makes_video, Ability::MakeVideo),
    ];
    let all = all.into_iter().filter(|(has, _)| *has);
    all.map(|(_, ability)| ability).collect()
}

/// The entry of a model in the list of llama-lb.
pub fn find<'a>(models: &'a Value, name: &str) -> Option<&'a Value> {
    let mut models = models["data"].as_array()?.iter();
    models.find(|model| model["id"] == name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Video,
}

/// What a message wants from a model for pictures or videos. It is stored with the message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub kind: Kind,
    pub model: String,
    /// Such as `1024x1024`. Without it, the engine decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// The number of pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n: Option<usize>,
    /// The length of a video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
}

impl Order {
    /// Whether it makes sense for a message with this text and so many pictures.
    pub fn fits(&self, text: &str, pictures: usize) -> bool {
        let is_size = |size: &String| {
            let is_side = |side: &str| side.parse().is_ok_and(|n: u32| (16..=8192).contains(&n));
            let sides = size.split_once('x');
            sides.is_some_and(|(width, height)| is_side(width) && is_side(height))
        };
        let has_options = match self.kind {
            Kind::Image => {
                self.seconds.is_none() && self.n.is_none_or(|n| (1..=MAX_PICTURES).contains(&n))
            }
            Kind::Video => {
                let is_length = |seconds| (1..=MAX_SECONDS).contains(&seconds);
                let has_input = !text.is_empty() && pictures <= 1;
                has_input && self.n.is_none() && self.seconds.is_none_or(is_length)
            }
        };
        has_options && self.size.as_ref().is_none_or(is_size)
    }

    /// Whether a model in the list of llama-lb is of this kind.
    pub fn suits(&self, model: &Value) -> bool {
        let abilities = abilities(model);
        let wanted: &[Ability] = match self.kind {
            Kind::Image => &[Ability::MakeImage, Ability::EditImage],
            Kind::Video => &[Ability::MakeVideo],
        };
        wanted.iter().any(|ability| abilities.contains(ability))
    }

    fn fields(&self, prompt: &str) -> Map<String, Value> {
        let mut fields = Map::new();
        fields.insert("model".into(), self.model.clone().into());
        // Upscalers have no use for one.
        if !prompt.is_empty() {
            fields.insert("prompt".into(), prompt.into());
        }
        if let Some(size) = &self.size {
            fields.insert("size".into(), size.clone().into());
        }
        if let Some(seconds) = self.seconds {
            fields.insert("seconds".into(), seconds.into());
        }
        fields
    }
}

/// Makes pictures from a text, or changes the given ones. Dropping the future cancels it. What is
/// transparent in the mask may change.
///
/// Several come one after the other, because many engines make only one at a time and refuse `n`.
/// If one fails, those before it count.
pub async fn make_pictures(
    llama_lb: &LlamaLb,
    key: &Secret,
    order: &Order,
    prompt: &str,
    pictures: Vec<File>,
    mask: Option<File>,
) -> Result<Vec<File>, AskError> {
    let mut all: Vec<File> = Vec::new();
    for _ in 0..order.n.unwrap_or(1) {
        let (pictures, mask) = (pictures.clone(), mask.clone());
        match make_once(llama_lb, key, order, prompt, pictures, mask, all.len()).await {
            Ok(made) => all.extend(made),
            Err(error) if all.is_empty() => return Err(error),
            Err(error) => {
                tracing::warn!("only {} pictures were made: {error:?}", all.len());
                break;
            }
        }
    }
    Ok(all)
}

async fn make_once(
    llama_lb: &LlamaLb,
    key: &Secret,
    order: &Order,
    prompt: &str,
    pictures: Vec<File>,
    mask: Option<File>,
    before: usize,
) -> Result<Vec<File>, AskError> {
    let path = if pictures.is_empty() {
        "/v1/images/generations"
    } else {
        "/v1/images/edits"
    };
    // OpenAI has the brackets for several files, and some engines know only the name without them.
    let name = if pictures.len() == 1 {
        "image"
    } else {
        "image[]"
    };
    let pictures = pictures.into_iter().map(|file| (name, file));
    let files = pictures.chain(mask.map(|mask| ("mask", mask))).collect();
    let made = llama_lb.make(key, path, order.fields(prompt), files);
    let body = read_up_to(made.await?, MAX_ANSWER).await;
    let body: Value = body
        .ok()
        .flatten()
        .and_then(|body| serde_json::from_slice(&body).ok())
        .unwrap_or_default();
    let data = body["data"].as_array().into_iter().flatten();
    let made: Vec<File> = data
        .filter_map(|entry| STANDARD.decode(entry["b64_json"].as_str()?).ok())
        .enumerate()
        .filter_map(|(at, content)| picture(&format!("picture-{}", before + at + 1), content))
        .collect();
    if made.is_empty() {
        tracing::warn!("the answer of {} has no pictures", order.model);
        return Err(AskError::Other(String::new()));
    }
    Ok(made)
}

/// A file with a picture, or None if it is something else. Only the content counts, because the
/// type that a client names can be wrong.
pub fn picture(name: &str, content: Vec<u8>) -> Option<File> {
    let (mime, extension) = if content.starts_with(b"\x89PNG\r\n\x1a\n") {
        ("image/png", "png")
    } else if content.starts_with(b"\xff\xd8\xff") {
        ("image/jpeg", "jpg")
    } else if content.starts_with(b"RIFF") && content.get(8..12) == Some(b"WEBP") {
        ("image/webp", "webp")
    } else {
        return None;
    };
    Some(File {
        name: format!("{name}.{extension}"),
        mime: mime.to_owned(),
        content,
    })
}

/// Whether models take files of this type. The same types as in [`picture`].
pub fn is_picture(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/webp")
}

fn video(content: Vec<u8>) -> File {
    let (mime, name) = if content.get(4..8) == Some(b"ftyp") {
        ("video/mp4", "video.mp4")
    } else if content.starts_with(b"\x1a\x45\xdf\xa3") {
        ("video/webm", "video.webm")
    } else {
        ("application/octet-stream", "video")
    };
    File {
        name: name.to_owned(),
        mime: mime.to_owned(),
        content,
    }
}

#[cfg(test)]
mod tests;
