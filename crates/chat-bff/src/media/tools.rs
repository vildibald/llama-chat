//! The built-in tools, with which a chat model gets pictures and videos from other models.

use std::sync::Arc;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use super::{
    Ability, Kind, MAX_PICTURES, MAX_SECONDS, Order, SERVER, abilities, jobs, make_pictures,
};
use crate::{
    config::Secret,
    db::{FileInfo, Models, Preferred, User},
    llama_lb::AskError,
    state::App,
    tools::{File, Output, Server, Tool},
};

const MAKE_IMAGE: &str = "media__make_image";
const EDIT_IMAGE: &str = "media__edit_image";
const MAKE_VIDEO: &str = "media__make_video";

/// What a model can choose, and the size for it. Without one, the engine decides.
type Formats = [(&'static str, Option<&'static str>)];

const NEW_IMAGE: &Formats = &[
    ("square", Some("1024x1024")),
    ("landscape", Some("1216x832")),
    ("portrait", Some("832x1216")),
    ("large_square", Some("1536x1536")),
];
const EDITED_IMAGE: &Formats = &[
    ("same", None),
    ("square", Some("1024x1024")),
    ("landscape", Some("1216x832")),
    ("portrait", Some("832x1216")),
    ("large_square", Some("1536x1536")),
];
const VIDEO: &Formats = &[
    ("any", None),
    ("landscape", Some("832x480")),
    ("portrait", Some("480x832")),
    ("large_landscape", Some("1280x720")),
    ("large_portrait", Some("720x1280")),
];

/// The size for a format. The first one counts if the model has not chosen.
fn size_of(formats: &Formats, name: &str) -> Result<Option<String>, String> {
    let names = || formats.iter().map(|(name, _)| *name).collect::<Vec<_>>();
    let found = if name.is_empty() {
        formats.first()
    } else {
        formats.iter().find(|(known, _)| *known == name)
    };
    found
        .map(|(_, size)| size.map(str::to_owned))
        .ok_or_else(|| format!("Set format to one of these: {}.", names().join(", ")))
}

/// For the model, which tells the user.
pub const STORAGE_FULL: &str = "The storage of the user is full, so no file was saved. Do not try it \
                                again. Tell the user to delete old conversations that have pictures, \
                                videos or files.";

/// The models that the tools should use. The chat model can still take others.
#[derive(Clone, Copy, Default)]
pub struct Choices<'a> {
    /// Those that the user has chosen for the conversation.
    pub user: Models<'a>,
    /// Those of the admins, for whatever the user has not chosen.
    pub preferred: Option<&'a Preferred>,
}

/// Who has chosen a model.
enum Chosen<'a> {
    ByUser(&'a str),
    ByAdmin(&'a str),
}

impl<'a> Chosen<'a> {
    const fn name(&self) -> &'a str {
        match self {
            Self::ByUser(name) | Self::ByAdmin(name) => name,
        }
    }
}

/// What a call needs to know.
pub struct Context<'a> {
    pub app: &'a Arc<App>,
    pub user: &'a User,
    pub key: &'a Secret,
    pub conversation: &'a str,
    /// The list of llama-lb.
    pub models: &'a Value,
    pub choices: Choices<'a>,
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

/// The model that the user has chosen for this, or else the preferred one. It counts only if it can
/// do it: an upscaler, for example, makes no new pictures.
fn chosen<'a>(models: &Value, choices: Choices<'a>, ability: Ability) -> Option<Chosen<'a>> {
    let by_user = match ability {
        Ability::MakeImage | Ability::EditImage => choices.user.image,
        Ability::MakeVideo => choices.user.video,
        _ => return None,
    };
    let by_admin = choices.preferred.and_then(|models| models.of(ability));
    let able = able(models, ability);
    if able.contains(&by_user) {
        return Some(Chosen::ByUser(by_user));
    }
    by_admin
        .filter(|name| able.contains(name))
        .map(Chosen::ByAdmin)
}

/// The argument for the model, if there are several.
fn choice(models: &Value, choices: Choices<'_>, ability: Ability) -> Option<Value> {
    let mut able = able(models, ability);
    if able.len() < 2 {
        return None;
    }
    let about = chosen(models, choices, ability).map_or_else(
        || "Which model does the work".to_owned(),
        |by| {
            let chosen = by.name();
            // The first one is what models tend to take.
            able.sort_by_key(|&name| name != chosen);
            let reason = match by {
                Chosen::ByUser(_) => format!("The user has now chosen {chosen}"),
                Chosen::ByAdmin(_) => format!("Usually this is {chosen}"),
            };
            format!(
                "Which model does the work. {reason}, so take it, also if \
                 you took another one before. Take another one only if the user asks for it, or if \
                 its name says that it is made for this work and {chosen} is not, such as an \
                 upscaler when the user wants to upscale a picture"
            )
        },
    );
    Some(json!({"type": "string", "enum": able, "description": about}))
}

/// The tools for which the user has a model. All arguments are required, see docs/tools.md.
pub fn server(models: &Value, choices: Choices<'_>) -> Option<Server> {
    let tool = |name: &str, title: &str, ability, description: &str, mut fields: Value| {
        if able(models, ability).is_empty() {
            return None;
        }
        if let Some(choice) = choice(models, choices, ability) {
            fields["model"] = choice;
        }
        let required: Vec<_> = fields.as_object()?.keys().cloned().collect();
        Some(Tool {
            name: name.to_owned(),
            title: title.to_owned(),
            description: description.to_owned(),
            parameters: json!({"type": "object", "properties": fields, "required": required}),
        })
    };
    let format = |formats: &Formats, description: &str| {
        let names: Vec<_> = formats.iter().map(|(name, _)| *name).collect();
        json!({"type": "string", "enum": names, "description": description})
    };
    let count = json!({
        "type": "integer", "minimum": 1, "maximum": MAX_PICTURES,
        "description": "How many variants to make. 1 unless the user wants more",
    });
    let pictures = |description: String| json!({"type": "array", "items": {"type": "integer"}, "description": description});
    let tools = [
        tool(
            MAKE_IMAGE,
            "make_image",
            Ability::MakeImage,
            "Makes a new picture from a description. Use it whenever the user wants a picture. \
             Example: {\"prompt\": \"A red fox in fresh snow, morning light, photo\", \
             \"format\": \"landscape\", \"count\": 1}",
            json!({
                "prompt": {
                    "type": "string",
                    "description": "What the picture shows and its style, in detail, in English",
                },
                "format": format(NEW_IMAGE, "The one that suits the picture"),
                "count": count,
            }),
        ),
        tool(
            EDIT_IMAGE,
            "edit_image",
            Ability::EditImage,
            "Changes, combines or upscales pictures of this conversation, and returns a new \
             picture. Example: {\"pictures\": [2], \"prompt\": \"Make the sky darker, keep \
             everything else\", \"format\": \"same\", \"count\": 1}",
            json!({
                "pictures": pictures(format!(
                    "The numbers of 1 to {MAX_PICTURES} pictures. [2] is picture 2"
                )),
                "prompt": {
                    "type": "string",
                    "description": "What to change, in English. Empty for a model that only upscales",
                },
                "format": format(
                    EDITED_IMAGE,
                    "same keeps the size, which is right unless the user wants another one",
                ),
                "count": count,
            }),
        ),
        tool(
            MAKE_VIDEO,
            "make_video",
            Ability::MakeVideo,
            "Starts a short video, which takes minutes. Example: {\"prompt\": \"Waves roll onto \
             a beach, the camera moves slowly to the left\", \"pictures\": [], \"format\": \"landscape\", \
             \"seconds\": 5}",
            json!({
                "prompt": {
                    "type": "string",
                    "description": "What happens in the video, in detail, in English",
                },
                "pictures": pictures(
                    "[] for a new scene, or the number of the picture that the video begins with"
                        .to_owned()
                ),
                "format": format(
                    VIDEO,
                    "The one that the user wants or that fits the picture. any if you do not know. \
                     The large ones take much longer",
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
    count: Option<usize>,
    model: Option<String>,
}

#[derive(Deserialize)]
struct EditImage {
    pictures: Vec<usize>,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    format: String,
    count: Option<usize>,
    model: Option<String>,
}

#[derive(Deserialize)]
struct MakeVideo {
    prompt: String,
    #[serde(default)]
    pictures: Vec<usize>,
    #[serde(default)]
    format: String,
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
        let order = Order {
            kind: Kind::Image,
            model: self.choose(input.model, Ability::MakeImage)?,
            size: size_of(NEW_IMAGE, &input.format)?,
            n: several(input.count),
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
            size: size_of(EDITED_IMAGE, &input.format)?,
            n: several(input.count),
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
        let (made, wanted) = (files.len(), order.n.unwrap_or(1));
        let done = if made < wanted {
            format!("Only {made} of {wanted} pictures could be made.")
        } else {
            "Done.".to_owned()
        };
        Ok(Output {
            text: format!(
                "{done} The user already sees the result, so do not link to it. You cannot see it."
            ),
            files,
            model: Some(order.model.clone()),
            ..Output::default()
        })
    }

    async fn make_video(&self, arguments: Map<String, Value>) -> Result<Output, String> {
        let input: MakeVideo = parse(arguments)?;
        if input.pictures.len() > 1 {
            return Err("A video can begin with one picture only.".to_owned());
        }
        let model = self.choose(input.model, Ability::MakeVideo)?;
        let start = jobs::Start {
            user: self.user.clone(),
            key: self.key.clone(),
            conversation: self.conversation.to_owned(),
            order: Order {
                kind: Kind::Video,
                model: model.clone(),
                size: size_of(VIDEO, &input.format)?,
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
            model: Some(model),
            ..Output::default()
        })
    }

    fn choose(&self, name: Option<String>, ability: Ability) -> Result<String, String> {
        let able = able(self.models, ability);
        let chosen = chosen(self.models, self.choices, ability);
        match name.or_else(|| chosen.map(|by| by.name().to_owned())) {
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

/// The number of pictures, if it is not the usual one.
fn several(count: Option<usize>) -> Option<usize> {
    count
        .map(|count| count.min(MAX_PICTURES))
        .filter(|&count| count > 1)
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
