//! Reads skills in the format of <https://agentskills.io/specification>, from the binary and from
//! the folder of the operator.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use rust_embed::Embed;
use serde::Deserialize;
use serde_yaml_ng::Value;

use super::{Skill, Skills};
use crate::config;

const MAIN: &str = "SKILL.md";
/// In `metadata`. The standard has no field for it.
const TOOLS: &str = "llama-chat-tools";
/// The other fields of the standard, which mean nothing here.
const UNUSED: [&str; 3] = ["license", "compatibility", "allowed-tools"];

const MAX_NAME: usize = 64;
const MAX_DESCRIPTION: usize = 1024;
/// Of one file. As much as the model can read of the result of a tool.
const MAX_BYTES: usize = 100_000;
const MAX_FILES: usize = 200;
/// Folders in folders. Also ends a loop of links.
const MAX_DEPTH: usize = 5;

#[derive(Embed)]
#[folder = "skills"]
struct BuiltIn;

/// The files of a skill by their path.
type Files = BTreeMap<String, Vec<u8>>;

#[derive(Deserialize)]
struct Front {
    name: String,
    description: String,
    #[serde(default)]
    metadata: Option<BTreeMap<String, Value>>,
    #[serde(flatten)]
    others: BTreeMap<String, Value>,
}

impl Skills {
    /// # Errors
    ///
    /// When the folder cannot be read or a skill in it is wrong; the message names all problems.
    pub fn load(config: &config::Skills) -> Result<Self> {
        let mut skills = BTreeMap::new();
        let mut problems = Vec::new();
        let mut add = |name: String, files: Files| match parse(&name, files) {
            Ok(skill) => {
                skills.insert(name, skill);
            }
            Err(problem) => problems.push(format!("{name}: {problem:#}")),
        };
        if config.built_in {
            for (name, files) in built_in() {
                add(name, files);
            }
        }
        if let Some(path) = &config.path {
            let folders = folders(path)
                .with_context(|| format!("skills.path: reading {}", path.display()))?;
            for (name, folder) in folders {
                let mut files = Files::new();
                collect(&folder, "", 0, &mut files)
                    .with_context(|| format!("skills.path: reading {}", folder.display()))?;
                add(name, files);
            }
        }
        if !problems.is_empty() {
            bail!("skills are invalid:\n  {}", problems.join("\n  "));
        }
        Ok(Self(skills))
    }
}

fn built_in() -> BTreeMap<String, Files> {
    let mut skills: BTreeMap<String, Files> = BTreeMap::new();
    for path in BuiltIn::iter() {
        if let (Some((name, file)), Some(found)) = (path.split_once('/'), BuiltIn::get(&path)) {
            let files = skills.entry(name.to_owned()).or_default();
            files.insert(file.to_owned(), found.data.into_owned());
        }
    }
    skills
}

/// What is in a folder, without hidden entries. Kubernetes adds some to mounted ones.
fn entries(path: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(path)? {
        let path = entry?.path();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !name.starts_with('.') {
            entries.push((name.into_owned(), path));
        }
    }
    entries.sort();
    Ok(entries)
}

/// The folder of each skill. Files next to them, such as a readme, do not matter.
fn folders(path: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut entries = entries(path)?;
    entries.retain(|(_, path)| path.is_dir());
    Ok(entries)
}

fn collect(folder: &Path, prefix: &str, depth: usize, files: &mut Files) -> Result<()> {
    for (name, path) in entries(folder)? {
        let name = format!("{prefix}{name}");
        if path.is_dir() {
            if depth < MAX_DEPTH {
                collect(&path, &format!("{name}/"), depth + 1, files)?;
            }
            continue;
        }
        let size = fs::metadata(&path)?.len();
        if name != MAIN && size > MAX_BYTES as u64 {
            tracing::warn!("left out {}: larger than 100 KB", path.display());
            continue;
        }
        if files.len() > MAX_FILES {
            bail!("more than {MAX_FILES} files");
        }
        files.insert(name, fs::read(&path)?);
    }
    Ok(())
}

fn parse(folder: &str, mut files: Files) -> Result<Skill> {
    let main = files.remove(MAIN);
    let main = main.with_context(|| format!("there is no {MAIN}"))?;
    if main.len() > MAX_BYTES {
        bail!("{MAIN} is larger than 100 KB");
    }
    let main = String::from_utf8(main).with_context(|| format!("{MAIN} is not UTF-8"))?;
    let main = main.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let parts = main
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"));
    let (front, instructions) = parts
        .with_context(|| format!("{MAIN} must begin with name and description between two ---"))?;
    let front: Front =
        serde_yaml_ng::from_str(front).with_context(|| format!("the beginning of {MAIN}"))?;
    check_name(&front.name, folder)?;
    let description = front.description.split_whitespace().collect::<Vec<_>>();
    let description = description.join(" ");
    if !(1..=MAX_DESCRIPTION).contains(&description.chars().count()) {
        bail!("description: needs 1 to {MAX_DESCRIPTION} characters");
    }
    let instructions = instructions.trim();
    if instructions.is_empty() {
        bail!("{MAIN} has no instructions");
    }
    for field in front.others.keys() {
        if !UNUSED.contains(&field.as_str()) {
            tracing::warn!("the skill {folder} has a field that means nothing here: {field}");
        }
    }
    let tools = front.metadata.unwrap_or_default().remove(TOOLS);
    let tools = match tools {
        None => Vec::new(),
        Some(Value::String(names)) => names.split_whitespace().map(str::to_owned).collect(),
        Some(_) => bail!("metadata.{TOOLS}: must be a text with names, separated by spaces"),
    };
    let mut texts = BTreeMap::new();
    for (path, content) in files {
        if let Ok(text) = String::from_utf8(content) {
            texts.insert(path, text);
        } else {
            tracing::warn!("left out {path} of the skill {folder}: not a text");
        }
    }
    Ok(Skill {
        description,
        instructions: instructions.to_owned(),
        tools,
        files: texts,
    })
}

fn check_name(name: &str, folder: &str) -> Result<()> {
    let is_allowed = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-';
    let has_words = name.split('-').all(|word| !word.is_empty());
    if name.len() > MAX_NAME || !name.bytes().all(is_allowed) || !has_words {
        bail!(
            "name: {name:?} must have 1 to {MAX_NAME} characters: a-z, 0-9 and single - between them"
        );
    }
    if name != folder {
        bail!("name: {name:?} must be the name of the folder");
    }
    Ok(())
}
