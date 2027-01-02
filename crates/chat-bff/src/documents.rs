//! Documents that users attach to messages, see docs/chat.md. Models get their text. Text files are
//! read here, and PDF and Office files by `services/chat-docs`.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};

use crate::{
    auth::Failure,
    db::{Db, FileInfo},
    tools::{File, Output, Server, Tool, Tools, number},
};

/// How many documents a message can have.
pub const MAX: usize = 4;
/// The tool of chat-docs. Models do not get it.
pub const READER: &str = "docs__read_attachment";
/// The tools of chat-docs that change a file or show its details. They need its content, but a model
/// only gives its number.
const WITH_FILE: [&str; 6] = [
    "docs__edit_xlsx",
    "docs__edit_docx",
    "docs__edit_pptx",
    "docs__read_xlsx",
    "docs__read_docx",
    "docs__read_pptx",
];
const FILE: &str = "file";
/// Of a file for these tools, as many as a message can have. chat-docs takes requests of 30 MB,
/// and base64 makes files longer by a third.
const MAX_SENT: usize = 20 << 20;
/// The name of the built-in tool in the list of servers.
pub const SERVER: &str = "files";
const READ: &str = "files__read_file";
/// How many characters a model gets of all documents of a message, and of each call of the tool.
/// Local models often have room for only a few of such texts.
const MAX_SHOWN: usize = 40_000;

const PDF: &str = "application/pdf";
const TEXT: &str = "text/plain";
const OFFICE: &str = "application/vnd.openxmlformats-officedocument.";

/// The texts of documents by their id.
pub type Texts = HashMap<String, String>;

/// A document with its text.
pub async fn read(
    tools: &dyn Tools,
    name: &str,
    content: Vec<u8>,
) -> Result<(File, String), Failure> {
    let refused = |reason: &str| Failure::UnreadableFile(format!("{name}: {reason}"));
    let head = &content[..content.len().min(1024)];
    let is_pdf = head.windows(5).any(|bytes| bytes == b"%PDF-");
    let (mime, text) = if is_pdf || content.starts_with(b"PK\x03\x04") {
        if !tools.has(READER) {
            return Err(refused("This server cannot read this type of file."));
        }
        let text = ask(tools, &content).await.map_err(|why| refused(&why))?;
        let mime = if is_pdf {
            PDF.to_owned()
        } else {
            office_type(name)
        };
        (mime, text)
    } else if content.starts_with(b"\xd0\xcf\x11\xe0") {
        return Err(refused(
            "It is protected by a password or in an old format. Save it as .docx, .xlsx or .pptx \
             without a password.",
        ));
    } else if content.starts_with(b"{\\rtf") {
        return Err(refused("Save it as .docx or PDF."));
    } else {
        let text = plain(&content).ok_or_else(|| {
            refused("It is no PDF, .docx, .xlsx or .pptx file, and no text in UTF-8.")
        })?;
        (TEXT.to_owned(), text)
    };
    if text.trim().is_empty() {
        return Err(refused("It is empty."));
    }
    let name = name.to_owned();
    Ok((
        File {
            name,
            mime,
            content,
        },
        text,
    ))
}

async fn ask(tools: &dyn Tools, content: &[u8]) -> Result<String, String> {
    let arguments = Map::from_iter([("content".to_owned(), STANDARD.encode(content).into())]);
    let output = tools.call(READER, arguments).await;
    if output.is_error {
        return Err(output.text);
    }
    let file = output.files.into_iter().next();
    let text = file.and_then(|file| String::from_utf8(file.content).ok());
    text.ok_or_else(|| "It cannot be read.".to_owned())
}

/// Only for the preview and the download. A wrong one does no harm.
fn office_type(name: &str) -> String {
    let ending = name.rsplit('.').next().unwrap_or_default();
    let kind = match ending.to_ascii_lowercase().as_str() {
        "docx" => "wordprocessingml.document",
        "xlsx" => "spreadsheetml.sheet",
        "pptx" => "presentationml.presentation",
        _ => return "application/octet-stream".to_owned(),
    };
    format!("{OFFICE}{kind}")
}

/// The text of a file, or None if it is something else.
fn plain(content: &[u8]) -> Option<String> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks().0.iter().map(|pair| unit(*pair));
        String::from_utf16(&units.collect::<Vec<_>>()).ok()
    };
    let text = if let Some(rest) = content.strip_prefix(b"\xff\xfe") {
        wide(rest, u16::from_le_bytes)?
    } else if let Some(rest) = content.strip_prefix(b"\xfe\xff") {
        wide(rest, u16::from_be_bytes)?
    } else {
        let content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
        str::from_utf8(content).ok()?.to_owned()
    };
    // Colors in logs have an escape.
    let is_strange = |c: char| c.is_ascii_control() && !"\t\n\r\x0c\x1b".contains(c);
    (!text.contains(is_strange)).then_some(text)
}

/// The documents among the files of a message.
fn among(files: &[FileInfo]) -> impl Iterator<Item = (&FileInfo, usize)> {
    files.iter().filter_map(|file| Some((file, file.chars?)))
}

/// Whether a file that a tool has made gets a number, so that it can be read and changed.
pub fn is_office(file: &FileInfo) -> bool {
    file.mime.starts_with(OFFICE)
}

/// Whether a tool needs the content of a file.
pub fn takes_file(tool: &str) -> bool {
    WITH_FILE.contains(&tool)
}

/// A tool of an MCP server as models get it. None if it is not for them.
pub fn for_models(mut tool: Tool) -> Option<Tool> {
    if tool.name == READER {
        return None;
    }
    if takes_file(&tool.name)
        && let Some(file) = tool.parameters["properties"].get_mut(FILE)
    {
        *file = json!({
            "type": "integer",
            "description": "The number of the file, such as 2 for file 2",
        });
    }
    Some(tool)
}

/// Runs a tool that changes or shows one of the files of a conversation.
pub async fn call_with_file(
    (db, user): (&Db, i64),
    tools: &dyn Tools,
    tool: &str,
    mut arguments: Map<String, Value>,
    all: &[FileInfo],
) -> Output {
    let found = number(&arguments, FILE).and_then(|number| all.get(number.checked_sub(1)?));
    let Some(info) = found else {
        return Output::error(if all.is_empty() {
            "There is no file in this conversation. Ask the user to attach it.".to_owned()
        } else {
            let names = all.iter().enumerate();
            let names = names.map(|(at, file)| format!("{} is {:?}", at + 1, file.name));
            let names = names.collect::<Vec<_>>().join(", ");
            format!("There is no such file. Set file to a number: {names}.")
        });
    };
    if info.size > MAX_SENT {
        return Output::error(format!("{:?} is too large for this tool.", info.name));
    }
    let file = match db.file(user, &info.id).await {
        Ok(Some(file)) => file,
        Ok(None) => return Output::error("The file is not there any more."),
        Err(error) => {
            tracing::error!("{error:#}");
            return Output::error("The file could not be read.");
        }
    };
    let content = STANDARD.encode(file.content);
    arguments.insert(
        FILE.to_owned(),
        json!({"name": file.name, "content": content}),
    );
    tools.call(tool, arguments).await
}

/// How much of each document of a message a model gets. Short ones leave their room to the others.
fn shares(files: &[FileInfo]) -> BTreeMap<&str, usize> {
    let mut documents: Vec<_> = among(files).collect();
    documents.sort_by_key(|(_, chars)| *chars);
    let (mut left, mut count) = (MAX_SHOWN, documents.len());
    let mut shares = BTreeMap::new();
    for (file, chars) in documents {
        let share = chars.min(left / count);
        shares.insert(file.id.as_str(), share);
        left -= share;
        count -= 1;
    }
    shares
}

/// What a model gets of the documents of a message.
pub fn explain(files: &[FileInfo], all: &[FileInfo], texts: &Texts) -> Vec<String> {
    let shares = shares(files);
    let documents = among(files).filter_map(|(file, chars)| {
        let number = all.iter().position(|known| known.id == file.id)? + 1;
        let text = texts.get(&file.id)?;
        let share = shares.get(file.id.as_str())?;
        let mut note = format!("[The user has attached file {number}: {:?}", file.name);
        if *share < chars {
            let _ = write!(note, ", {chars} characters. Here are the first {share}");
        }
        let part = part(text, 0, *share);
        Some(format!("{note}]\n{part}\n[End of file {number}]"))
    });
    documents.collect()
}

/// Some characters of a text.
pub fn part(text: &str, start: usize, count: usize) -> &str {
    let place =
        |text: &str, at: usize| text.char_indices().nth(at).map_or(text.len(), |(at, _)| at);
    let rest = &text[place(text, start)..];
    &rest[..place(rest, count)]
}

/// The tool for the rest of long documents.
pub fn server() -> Server {
    Server {
        name: SERVER.to_owned(),
        online: true,
        tools: vec![Tool {
            name: READ.to_owned(),
            title: "read_file".to_owned(),
            description: format!(
                "Reads on in a file that the user has attached. Long files are cut in the message \
                 after their first characters. Whenever the answer can be in the rest, read it \
                 with this tool before you answer. You get up to {MAX_SHOWN} characters at once."
            ),
            parameters: json!({
                "type": "object", "required": ["file", "start"],
                "properties": {
                    "file": {"type": "integer", "description": "The number of the file"},
                    "start": {
                        "type": "integer",
                        "description": "How many characters to skip, such as the number that you \
                                        have already",
                    },
                },
            }),
        }],
    }
}

pub fn is_built_in(tool: &str) -> bool {
    tool == READ
}

/// Whether a model did not get all of a document.
pub fn is_cut<'a>(mut messages: impl Iterator<Item = &'a [FileInfo]>) -> bool {
    messages.any(|files| {
        let shares = shares(files);
        among(files).any(|(file, chars)| shares.get(file.id.as_str()).is_some_and(|n| *n < chars))
    })
}

/// Runs the tool.
pub fn call(arguments: &Map<String, Value>, all: &[FileInfo], texts: &Texts) -> Output {
    let number = |field: &str| number(arguments, field);
    let found = number(FILE).and_then(|number| all.get(number.checked_sub(1)?));
    if let Some(file) = found.filter(|file| file.chars.is_none()) {
        return Output::error(format!(
            "A tool has made {:?}. What is in it follows from the calls of the tool. To look into it, \
             load the skill read-xlsx, read-docx or read-pptx if there is one.",
            file.name
        ));
    }
    let Some((file, text)) = found.and_then(|file| Some((file, texts.get(&file.id)?))) else {
        return Output::error(format!(
            "There is no such file. Set file to a number from 1 to {}.",
            all.len()
        ));
    };
    let (start, chars) = (
        number("start").unwrap_or_default(),
        file.chars.unwrap_or_default(),
    );
    if start >= chars {
        return Output::error(format!("The file ends after {chars} characters."));
    }
    let end = chars.min(start + MAX_SHOWN);
    let rest = if end < chars {
        format!("Read on with start {end}.")
    } else {
        "This is the end.".to_owned()
    };
    Output {
        text: format!(
            "{}\n[Characters {start} to {end} of {chars} in {:?}. {rest}]",
            part(text, start, MAX_SHOWN),
            file.name
        ),
        ..Output::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(id: &str, chars: Option<usize>) -> FileInfo {
        FileInfo {
            id: id.into(),
            name: format!("{id}.txt"),
            mime: TEXT.into(),
            size: 1,
            chars,
        }
    }

    #[test]
    fn only_text_is_text() {
        for (content, expected) in [
            (&b"a,\xc4\x8d\r\n"[..], Some("a,č\r\n")),
            (b"\xef\xbb\xbfa", Some("a")),
            (b"\xff\xfea\0\x0d\x01", Some("ač")),
            (b"\xfe\xff\0a", Some("a")),
            (b"a\xe8", None),
            (b"a\0", None),
            (b"\x7fELF", None),
        ] {
            assert_eq!(plain(content).as_deref(), expected, "{content:?}");
        }
    }

    #[test]
    fn short_documents_leave_room_for_long_ones() {
        let files = [
            info("a", Some(90_000)),
            info("picture", None),
            info("b", Some(1000)),
            info("c", Some(30_000)),
        ];
        let shares = shares(&files);
        let expected = [("a", 19_500), ("b", 1000), ("c", 19_500)];
        assert_eq!(shares, BTreeMap::from(expected));
        assert!(is_cut([&files[..]].into_iter()));
        assert!(!is_cut([&files[1..3], &files[3..]].into_iter()));
    }

    #[test]
    fn parts_follow_each_other() {
        let text = "č".repeat(MAX_SHOWN) + "end";
        let all = [info("a", Some(MAX_SHOWN + 3))];
        let texts = Texts::from([("a".to_owned(), text)]);
        let call = |arguments: Value| call(arguments.as_object().unwrap(), &all, &texts);
        let first = call(json!({"file": 1, "start": 3}));
        assert!(first.text.starts_with('č') && !first.is_error);
        assert!(first.text.contains("end\n[Characters 3 to 40003 of"));
        let first = call(json!({"file": "1"}));
        assert!(first.text.ends_with("Read on with start 40000.]"));
        let last = call(json!({"file": 1, "start": "40000"}));
        assert_eq!(
            last.text,
            "end\n[Characters 40000 to 40003 of 40003 in \"a.txt\". This is the end.]"
        );
        for wrong in [json!({}), json!({"file": 0}), json!({"file": 2})] {
            assert!(call(wrong).text.ends_with("from 1 to 1."));
        }
        let after = call(json!({"file": 1, "start": 40_003}));
        assert_eq!(
            after,
            Output::error("The file ends after 40003 characters.")
        );
    }
}
