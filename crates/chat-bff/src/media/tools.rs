//! The built-in tools, with which a chat model gets pictures and videos from other models.

use std::sync::Arc;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use super::{
    Ability, Kind, MAX_PICTURES, MAX_SECONDS, Order, SERVER, abilities, jobs, make_pictures,
};
use crate::{
    config::Secret,
    db::{FileInfo, User},
    llama_lb::AskError,
    state::App,
    tools::{File, Output, Server, Tool},
};

const MAKE_IMAGE: &str = "media__make_image";
const EDIT_IMAGE: &str = "media__edit_image";
const MAKE_VIDEO: &str = "media__make_video";

/// For the model, which tells the user.
pub const STORAGE_FULL: &str = "The storage of the user is full, so no file was saved. Do not try it \
                                again. Tell the user to delete old conversations that have pictures, \
                                videos or files.";

/// What a call needs to know.
pub struct Context<'a> {
    pub app: &'a Arc<App>,
    pub user: &'a User,
    pub key: &'a Secret,
    pub conversation: &'a str,
    /// The list of llama-lb.
    pub models: &'a Value,
    /// Those of the conversation. The model names them by their position, from 1.
    pub pictures: &'a [FileInfo],
}

/// The models with an ability. Those made for it come before those that make a video first.
fn able(models: &Value, ability: Ability) -> Vec<&str> {
    let models = models["data"].as_array().into_iter().flatten();
    let mut able: Vec<_> = models
        .filter_map(|model| {
            let abilities = abilities(model);
            let makes_video = abilities.contains(&Ability::MakeVideo);
            let name = model["id"].as_str()?;
            abilities.contains(&ability).then_some((makes_video, name))
        })
        .collect();
    if ability == Ability::MakeImage {
        able.sort_by_key(|(makes_video, _)| *makes_video);
    }
    able.into_iter().map(|(_, name)| name).collect()
}

/// The tools for which the user has a model. All arguments are required, see docs/tools.md.
pub fn server(models: &Value) -> Option<Server> {
    let tool = |name: &str, title: &str, ability, description: &str, mut fields: Value| {
        let able = able(models, ability);
        if able.is_empty() {
            return None;
        }
        if able.len() > 1 {
            fields["model"] = json!({
                "type": "string", "enum": able, "description": "Which model does the work",
            });
        }
        let required: Vec<_> = fields.as_object()?.keys().cloned().collect();
        Some(Tool {
            name: name.to_owned(),
            title: title.to_owned(),
            description: description.to_owned(),
            parameters: json!({"type": "object", "properties": fields, "required": required}),
        })
    };
    let format = json!({"type": "string", "enum": ["square", "landscape", "portrait"]});
    let pictures = |description: String| json!({"type": "array", "items": {"type": "integer"}, "description": description});
    let tools = [
        tool(
            MAKE_IMAGE,
            "make_image",
            Ability::MakeImage,
            "Makes a new picture from a description. Use it whenever the user wants a picture. \
             Example: {\"prompt\": \"A red fox in fresh snow, morning light, photo\", \
             \"format\": \"landscape\"}",
            json!({
                "prompt": {
                    "type": "string",
                    "description": "What the picture shows and its style, in detail, in English",
                },
                "format": format,
            }),
        ),
        tool(
            EDIT_IMAGE,
            "edit_image",
            Ability::EditImage,
            "Changes, combines or upscales pictures of this conversation, and returns a new \
             picture. Example: {\"pictures\": [2], \"prompt\": \"Make the sky darker, keep \
             everything else\"}",
            json!({
                "pictures": pictures(format!(
                    "The numbers of 1 to {MAX_PICTURES} pictures. [2] is picture 2"
                )),
                "prompt": {
                    "type": "string",
                    "description": "What to change, in English. Empty for a model that only upscales",
                },
            }),
        ),
        tool(
            MAKE_VIDEO,
            "make_video",
            Ability::MakeVideo,
            "Starts a short video, which takes minutes. Example: {\"prompt\": \"Waves roll onto \
             a beach, the camera moves slowly to the left\", \"pictures\": [], \"seconds\": 5}",
            json!({
                "prompt": {
                    "type": "string",
                    "description": "What happens in the video, in detail, in English",
                },
                "pictures": pictures(
                    "[] for a new scene, or the number of the picture that the video begins with"
                        .to_owned()
                ),
                "seconds": {"type": "integer", "description": "The length, such as 5"},
            }),
        ),
    ];
    let tools: Vec<_> = tools.into_iter().flatten().collect();
    (!tools.is_empty()).then(|| Server {
        name: SERVER.to_owned(),
        online: true,
        tools,
    })
}

pub fn is_built_in(name: &str) -> bool {
    [MAKE_IMAGE, EDIT_IMAGE, MAKE_VIDEO].contains(&name)
}

#[derive(Deserialize)]
struct MakeImage {
    prompt: String,
    #[serde(default)]
    format: String,
    model: Option<String>,
}

#[derive(Deserialize)]
struct EditImage {
    pictures: Vec<usize>,
    #[serde(default)]
    prompt: String,
    model: Option<String>,
}

#[derive(Deserialize)]
struct MakeVideo {
    prompt: String,
    #[serde(default)]
    pictures: Vec<usize>,
    seconds: Option<u32>,
    model: Option<String>,
}

impl Context<'_> {
    /// Dropping the future cancels the call.
    pub async fn call(&self, name: &str, arguments: Map<String, Value>) -> Output {
        match self.app.is_storage_full(self.user.id).await {
            Ok(false) => {}
            Ok(true) => return Output::error(STORAGE_FULL),
            Err(error) => {
                tracing::error!("{error:#}");
                return Output::error("This does not work right now.");
            }
        }
        let output = match name {
            MAKE_IMAGE => self.make_image(arguments).await,
            EDIT_IMAGE => self.edit_image(arguments).await,
            _ => self.make_video(arguments).await,
        };
        output.unwrap_or_else(Output::error)
    }

    async fn make_image(&self, arguments: Map<String, Value>) -> Result<Output, String> {
        let input: MakeImage = parse(arguments)?;
        let size = match input.format.as_str() {
            "landscape" => "1216x832",
            "portrait" => "832x1216",
            _ => "1024x1024",
        };
        let order = Order {
            kind: Kind::Image,
            model: self.choose(input.model, Ability::MakeImage)?,
            size: Some(size.to_owned()),
            n: None,
            seconds: None,
        };
        self.images(&order, need(&input.prompt)?, Vec::new()).await
    }

    async fn edit_image(&self, arguments: Map<String, Value>) -> Result<Output, String> {
        let input: EditImage = parse(arguments)?;
        if !(1..=MAX_PICTURES).contains(&input.pictures.len()) {
            return Err(format!("Give the numbers of 1 to {MAX_PICTURES} pictures."));
        }
        let order = Order {
            kind: Kind::Image,
            model: self.choose(input.model, Ability::EditImage)?,
            size: None,
            n: None,
            seconds: None,
        };
        let pictures = self.load(&input.pictures).await?;
        self.images(&order, input.prompt.trim(), pictures).await
    }

    async fn images(
        &self,
        order: &Order,
        prompt: &str,
        pictures: Vec<File>,
    ) -> Result<Output, String> {
        let llama_lb = &self.app.llama_lb;
        let made = make_pictures(llama_lb, self.key, order, prompt, pictures, None);
        let files = made.await.map_err(explain)?;
        Ok(Output {
            text:
                "Done. The user already sees the result, so do not link to it. You cannot see it."
                    .to_owned(),
            files,
            ..Output::default()
        })
    }

    async fn make_video(&self, arguments: Map<String, Value>) -> Result<Output, String> {
        let input: MakeVideo = parse(arguments)?;
        if input.pictures.len() > 1 {
            return Err("A video can begin with one picture only.".to_owned());
        }
        let start = jobs::Start {
            user: self.user.clone(),
            key: self.key.clone(),
            conversation: self.conversation.to_owned(),
            order: Order {
                kind: Kind::Video,
                model: self.choose(input.model, Ability::MakeVideo)?,
                size: None,
                n: None,
                seconds: input.seconds.map(|seconds| seconds.clamp(1, MAX_SECONDS)),
            },
            prompt: need(&input.prompt)?.to_owned(),
            first_frame: self.load(&input.pictures).await?.pop(),
        };
        let id = jobs::start(self.app, start).await.map_err(explain)?;
        Ok(Output {
            text: "The video is being made now, which takes minutes. The user sees its progress, \
                   and the video when it is done. Do not start it again."
                .to_owned(),
            videos: vec![id],
            ..Output::default()
        })
    }

    fn choose(&self, name: Option<String>, ability: Ability) -> Result<String, String> {
        let able = able(self.models, ability);
        match name {
            Some(name) if able.contains(&name.as_str()) => Ok(name),
            None if able.len() == 1 => Ok(able[0].to_owned()),
            _ => Err(format!("Set model to one of these: {}.", able.join(", "))),
        }
    }

    /// The pictures with these numbers.
    async fn load(&self, numbers: &[usize]) -> Result<Vec<File>, String> {
        let mut files = Vec::new();
        for number in numbers {
            let at = number.checked_sub(1);
            let info = at.and_then(|at| self.pictures.get(at)).ok_or_else(|| {
                let count = self.pictures.len();
                format!("There is no picture {number}. This conversation has {count} pictures.")
            })?;
            let file = self.app.db.file(self.user.id, &info.id).await;
            let file = file.unwrap_or_else(|error| {
                tracing::error!("{error:#}");
                None
            });
            files.push(file.ok_or_else(|| format!("Picture {number} cannot be read."))?);
        }
        Ok(files)
    }
}

fn parse<T: DeserializeOwned>(arguments: Map<String, Value>) -> Result<T, String> {
    serde_json::from_value(arguments.into())
        .map_err(|error| format!("The arguments are wrong: {error}."))
}

fn need(prompt: &str) -> Result<&str, String> {
    let prompt = prompt.trim();
    let is_there = !prompt.is_empty();
    is_there
        .then_some(prompt)
        .ok_or_else(|| "The prompt is empty.".to_owned())
}

/// For the model, which tells the user.
fn explain(error: AskError) -> String {
    match error {
        AskError::Busy => {
            "All models for this are busy. The user can try again shortly.".to_owned()
        }
        AskError::NotFound | AskError::Refused => "The user may not use this model.".to_owned(),
        AskError::Other(message) if message.is_empty() => "The model for this failed.".to_owned(),
        AskError::Other(message) => format!("The model for this failed: {message}"),
    }
}
