//! Skills: instructions for a kind of task, which the model loads when it needs them, and the tools
//! that come with them. See docs/skills.md.

mod read;

use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    sync::Arc,
};

use axum::{Extension, Json, Router, extract::State, middleware, routing::get};
use serde_json::{Map, Value, json};

use crate::{
    auth::{self, Session},
    state::App,
    tools::{self, Output, Server, Tool},
};

/// The name of the server that the tools seem to come from.
pub const SERVER: &str = "skills";
const LOAD: &str = "skills__load";
const READ_FILE: &str = "skills__read_file";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Skill {
    description: String,
    /// Markdown.
    instructions: String,
    /// The names of the tools that the model gets only together with the instructions.
    tools: Vec<String>,
    /// What the instructions can refer to, by its path in the folder.
    files: BTreeMap<String, String>,
}

/// All skills by their name. They are read once, at the start.
#[derive(Debug, Default)]
pub struct Skills(BTreeMap<String, Skill>);

/// What the model gets to use for its next answer.
#[derive(Debug, Default)]
pub struct Offer {
    pub tools: Vec<Tool>,
    /// The tools that need a skill first, with its name.
    hidden: BTreeMap<String, String>,
}

impl Offer {
    /// Why a tool cannot be called, for the model.
    pub fn refusal(&self, tool: &str) -> Option<String> {
        if self.tools.iter().any(|offered| offered.name == tool) {
            return None;
        }
        Some(self.hidden.get(tool).map_or_else(
            || format!("There is no tool {tool:?}."),
            |skill| {
                format!(
                    "The tool did not run. First load the skill {skill:?} with {LOAD}, then call \
                     {tool:?} again."
                )
            },
        ))
    }
}

pub fn is_built_in(name: &str) -> bool {
    [LOAD, READ_FILE].contains(&name)
}

impl Skills {
    /// Those whose tools are there. A skill with instructions for tools that are missing would only
    /// confuse the model.
    fn usable<'a>(&'a self, on: &'a [Tool]) -> impl Iterator<Item = (&'a str, &'a Skill)> {
        let is_on = |name: &String| on.iter().any(|tool| tool.name == *name);
        let usable = move |skill: &Skill| skill.tools.is_empty() || skill.tools.iter().any(is_on);
        let skills = self.0.iter().filter(move |(_, skill)| usable(skill));
        skills.map(|(name, skill)| (name.as_str(), skill))
    }

    /// The built-in tools for the menu of the page. `on` are the tools of all other servers.
    pub fn server(&self, on: &[Tool]) -> Option<Server> {
        let usable: Vec<_> = self.usable(on).collect();
        let with_files = usable.iter().filter(|(_, skill)| !skill.files.is_empty());
        let with_files: Vec<_> = with_files.map(|(name, _)| *name).collect();
        let tools: Vec<_> = [load_tool(&usable), read_tool(&with_files)]
            .into_iter()
            .flatten()
            .collect();
        (!tools.is_empty()).then(|| Server {
            name: SERVER.to_owned(),
            online: true,
            tools,
        })
    }

    /// What to offer in a conversation. `on` are the tools of all other servers that are switched
    /// on, `off` the names of those that are not, and `pinned` the skills that the user wants.
    pub fn offer(
        &self,
        on: Vec<Tool>,
        off: &[String],
        pinned: &[String],
        items: &[Value],
    ) -> Offer {
        let (pinned, others): (Vec<_>, Vec<_>) = self
            .usable(&on)
            .partition(|(name, _)| pinned.iter().any(|pin| pin == name));
        let called = Called::of(items);
        let is_loaded = |name: &str| called.skills.contains(name);
        let loaded = others.iter().filter(|(name, _)| is_loaded(name));
        let active: Vec<_> = pinned.iter().chain(loaded).copied().collect();
        let with_files = active.iter().filter(|(_, skill)| !skill.files.is_empty());
        let with_files: Vec<_> = with_files.map(|(name, _)| *name).collect();

        // Loaded ones stay in the list. A list that changes makes the engine read the whole
        // conversation again.
        let load = load_tool(&others).filter(|_| !is_off(LOAD, off));
        let read = read_tool(&with_files).filter(|_| !is_off(READ_FILE, off));
        let mut hidden = BTreeMap::new();
        // Without a way to load skills, their tools have to be there.
        if load.is_some() {
            for (name, skill) in &others {
                let tools = skill.tools.iter();
                for tool in tools.filter(|name| on.iter().any(|tool| tool.name == **name)) {
                    let is_open = |(_, active): &(&str, &Skill)| active.tools.contains(tool);
                    // Conversations from before there were skills go on as they were.
                    if !active.iter().any(is_open) && !called.tools.contains(tool.as_str()) {
                        let name = (*name).to_owned();
                        hidden.entry(tool.clone()).or_insert(name);
                    }
                }
            }
        }
        let mut tools: Vec<_> = load.into_iter().chain(read).collect();
        tools.extend(
            on.into_iter()
                .filter(|tool| !hidden.contains_key(&tool.name)),
        );
        Offer { tools, hidden }
    }

    /// The instructions of the skills that the user wants in a conversation, for the model.
    pub fn pinned(&self, on: &[Tool], pinned: &[String]) -> Option<String> {
        let skills = self.usable(on);
        let skills = skills.filter(|(name, _)| pinned.iter().any(|pin| pin == name));
        let texts: Vec<_> = skills.map(|(name, skill)| skill.text(name)).collect();
        (!texts.is_empty()).then(|| {
            format!(
                "The user has chosen these skills for the conversation. Follow the instructions of \
                 a skill whenever a message is about its kind of task.\n\n{}",
                texts.join("\n\n")
            )
        })
    }

    /// Runs one of the built-in tools.
    pub fn call(&self, tool: &str, arguments: &Map<String, Value>) -> Output {
        let text = |field: &str| arguments.get(field).and_then(Value::as_str);
        let name = text("name").unwrap_or_default().trim();
        let Some(skill) = self.0.get(name) else {
            let names: Vec<_> = self.0.keys().map(String::as_str).collect();
            return Output::error(format!(
                "There is no skill {name:?}. Set name to one of these: {}.",
                names.join(", ")
            ));
        };
        if tool == LOAD {
            return Output {
                text: skill.text(name),
                ..Output::default()
            };
        }
        let path = text("path").unwrap_or_default().trim();
        let path = path.strip_prefix("./").unwrap_or(path);
        skill.files.get(path).map_or_else(
            || {
                Output::error(format!(
                    "The skill {name:?} has no file {path:?}. {}",
                    skill.file_list()
                ))
            },
            |content| Output {
                text: content.clone(),
                ..Output::default()
            },
        )
    }
}

impl Skill {
    /// The marks show the model where the instructions end.
    fn text(&self, name: &str) -> String {
        let mut text = format!("<skill name={name:?}>\n{}", self.instructions);
        if !self.files.is_empty() {
            let _ = write!(text, "\n\n{}", self.file_list());
        }
        text + "\n</skill>"
    }

    fn file_list(&self) -> String {
        let paths: Vec<_> = self.files.keys().map(String::as_str).collect();
        if paths.is_empty() {
            return "It has no files.".to_owned();
        }
        format!("Files to read with {READ_FILE}: {}.", paths.join(", "))
    }
}

/// What the model has called in a conversation.
#[derive(Default)]
struct Called {
    skills: BTreeSet<String>,
    tools: BTreeSet<String>,
}

impl Called {
    fn of(items: &[Value]) -> Self {
        let mut called = Self::default();
        for item in items.iter().filter(|item| item["type"] == "function_call") {
            let name = item["name"].as_str().unwrap_or_default();
            if name == LOAD {
                let arguments = item["arguments"].as_str().unwrap_or_default();
                let arguments: Value = serde_json::from_str(arguments).unwrap_or_default();
                let skill = arguments["name"].as_str().unwrap_or_default();
                called.skills.insert(skill.trim().to_owned());
            } else {
                called.tools.insert(name.to_owned());
            }
        }
        called
    }
}

fn is_off(tool: &str, off: &[String]) -> bool {
    off.iter().any(|name| name == SERVER || name == tool)
}

fn load_tool(skills: &[(&str, &Skill)]) -> Option<Tool> {
    let names: Vec<_> = skills.iter().map(|(name, _)| *name).collect();
    let mut description = "Loads a skill: instructions for a kind of task, often with more tools. \
                           When a message is about a task of one of these skills, load it before \
                           you do anything else, and also before you say that you cannot do it. \
                           Answer everything else without a skill. Once is enough: do not load a \
                           skill again whose instructions are already in the conversation:"
        .to_owned();
    for (name, skill) in skills {
        let _ = write!(description, "\n- {name}: {}", skill.description);
    }
    (!names.is_empty()).then(|| Tool {
        name: LOAD.to_owned(),
        title: "load".to_owned(),
        description,
        parameters: json!({
            "type": "object", "required": ["name"],
            "properties": {"name": {"type": "string", "enum": names}},
        }),
    })
}

fn read_tool(skills: &[&str]) -> Option<Tool> {
    (!skills.is_empty()).then(|| Tool {
        name: READ_FILE.to_owned(),
        title: "read_file".to_owned(),
        description: "Reads a file that belongs to a skill. Use it when the instructions of the \
                      skill refer to the file."
            .to_owned(),
        parameters: json!({
            "type": "object", "required": ["name", "path"],
            "properties": {
                "name": {"type": "string", "enum": skills, "description": "The skill"},
                "path": {"type": "string", "description": "Such as references/style.md"},
            },
        }),
    })
}

pub fn routes(app: &Arc<App>) -> Router<Arc<App>> {
    Router::new()
        .route("/api/skills", get(list))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(app),
            auth::require_session,
        ))
        .layer(middleware::from_fn(auth::guard))
}

async fn list(
    State(app): State<Arc<App>>,
    Extension(Session { user, .. }): Extension<Session>,
) -> Json<Value> {
    let on = tools::switched_on(tools::servers(&app, &user).await, &[]);
    let usable: BTreeSet<_> = app.skills.usable(&on).map(|(name, _)| name).collect();
    let skills = app.skills.0.iter().map(|(name, skill)| {
        json!({
            "name": name, "description": skill.description,
            "usable": usable.contains(name.as_str()),
        })
    });
    Json(json!({"skills": skills.collect::<Vec<_>>()}))
}

#[cfg(test)]
mod tests;
