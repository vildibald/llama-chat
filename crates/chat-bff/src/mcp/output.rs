//! Turns the result of a tool into text for the model and files for the user.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use mcp_client::model::{CallToolResult, ContentBlock, ResourceContents};

use crate::{
    media,
    tools::{File, Output},
};

/// More would leave no room for the conversation in most models.
const MAX_CHARS: usize = 100_000;
const MAX_NAME_CHARS: usize = 100;
const UNKNOWN: &str = "application/octet-stream";

/// With `is_seen`, the model gets to see the pictures.
pub fn read(result: CallToolResult, is_seen: bool) -> Output {
    let mut reader = Reader {
        is_seen,
        parts: Vec::new(),
        files: Vec::new(),
        left: MAX_CHARS,
    };
    let has_content = !result.content.is_empty();
    for block in result.content {
        reader.add(block);
    }
    // Servers should send the same as text, but some do not.
    if let Some(data) = result.structured_content.filter(|_| !has_content) {
        reader.text(&data.to_string());
    }
    if reader.parts.is_empty() && reader.files.is_empty() {
        reader
            .parts
            .push("The tool has finished without a result.".to_owned());
    }
    Output {
        text: reader.parts.join("\n"),
        files: reader.files,
        is_error: result.is_error == Some(true),
        is_seen,
        ..Output::default()
    }
}

struct Reader {
    is_seen: bool,
    parts: Vec<String>,
    files: Vec<File>,
    /// How many characters may follow.
    left: usize,
}

impl Reader {
    fn add(&mut self, block: ContentBlock) {
        match block {
            ContentBlock::Text(text) => self.text(&text.text),
            ContentBlock::Image(image) => self.file("picture", None, &image.mime_type, &image.data),
            ContentBlock::Audio(audio) => self.file("sound", None, &audio.mime_type, &audio.data),
            ContentBlock::Resource(embedded) => match embedded.resource {
                ResourceContents::TextResourceContents { uri, text, .. } => {
                    self.text(&format!("{uri}:\n{text}"));
                }
                ResourceContents::BlobResourceContents {
                    uri,
                    mime_type,
                    blob,
                    ..
                } => {
                    let mime = mime_type.as_deref().unwrap_or(UNKNOWN);
                    self.file("file", Some(&uri), mime, &blob);
                }
                _ => self.unknown(),
            },
            ContentBlock::ResourceLink(link) => {
                self.text(&format!("{}: {}", link.name, link.uri));
            }
            _ => self.unknown(),
        }
    }

    fn text(&mut self, text: &str) {
        if text.is_empty() || self.left == 0 {
            return;
        }
        if let Some((end, _)) = text.char_indices().nth(self.left) {
            self.left = 0;
            self.parts.push(format!(
                "{}\n[The rest is missing, because the result is longer than {MAX_CHARS} characters.]",
                &text[..end]
            ));
        } else {
            self.left -= text.chars().count();
            self.parts.push(text.to_owned());
        }
    }

    fn unknown(&mut self) {
        self.parts
            .push("[A part of the result has an unknown type.]".to_owned());
    }

    fn file(&mut self, kind: &str, uri: Option<&str>, mime: &str, data: &str) {
        let Ok(content) = STANDARD.decode(data) else {
            self.parts.push(format!("[A {kind} could not be read.]"));
            return;
        };
        let mime = clean_mime(mime);
        let name = uri.and_then(name_in).unwrap_or_else(|| {
            let number = self.files.len() + 1;
            extension(&mime).map_or_else(
                || format!("{kind}-{number}"),
                |extension| format!("{kind}-{number}.{extension}"),
            )
        });
        // Otherwise, models describe what they have not seen.
        if !(self.is_seen && media::is_picture(&mime)) {
            self.parts.push(format!(
                "[The user got the {kind} {name:?} ({mime}, {} bytes) with this result. You cannot see it.]",
                content.len()
            ));
        }
        self.files.push(File {
            name,
            mime,
            content,
        });
    }
}

/// The type without parameters. Everything else ends up in a header.
fn clean_mime(mime: &str) -> String {
    let mime = mime.split(';').next().unwrap_or_default().trim();
    let is_allowed = |c: u8| c.is_ascii_alphanumeric() || b"-+._".contains(&c);
    let is_part = |part: &str| !part.is_empty() && part.bytes().all(is_allowed);
    let parts = mime.split_once('/');
    let is_valid = parts.is_some_and(|(kind, subtype)| is_part(kind) && is_part(subtype));
    if is_valid && mime.len() <= MAX_NAME_CHARS {
        mime.to_ascii_lowercase()
    } else {
        UNKNOWN.to_owned()
    }
}

fn extension(mime: &str) -> Option<&str> {
    Some(match mime {
        "image/jpeg" => "jpg",
        "image/svg+xml" => "svg",
        "audio/mpeg" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "image/png" | "image/webp" | "image/gif" | "audio/ogg" | "audio/flac" => {
            mime.split_once('/')?.1
        }
        _ => return None,
    })
}

/// The last part of the path.
fn name_in(uri: &str) -> Option<String> {
    let path = uri.split(['?', '#']).next()?;
    let last = path.rsplit('/').next()?;
    let decoded = decode(last);
    let name: String = decoded
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\'))
        .take(MAX_NAME_CHARS)
        .collect();
    // A name such as `..` or `.bashrc` is not one for a download.
    let name = name.trim().trim_start_matches('.');
    (!name.is_empty()).then(|| name.to_owned())
}

/// Replaces `%20` and the like.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let code = text.get(at + 1..at + 3).filter(|_| byte == b'%');
        if let Some(decoded) = code.and_then(|code| u8::from_str_radix(code, 16).ok()) {
            out.push(decoded);
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use mcp_client::model::Resource;
    use serde_json::json;

    use super::*;

    fn success(content: Vec<ContentBlock>) -> Output {
        read(CallToolResult::success(content), false)
    }

    #[test]
    fn text_goes_to_the_model_and_files_to_the_user() {
        let blob = |uri: &str, data: &str| {
            let blob = json!({"type": "resource", "resource":
                {"uri": uri, "mimeType": "Application/PDF; a=\"b\"", "blob": data}});
            serde_json::from_value::<ContentBlock>(blob).unwrap()
        };
        let output = success(vec![
            ContentBlock::text("Done."),
            ContentBlock::image("QUJD", "image/png"),
            blob("file:///a/My%20plan.pdf?x=1", "QUI="),
            ContentBlock::ResourceLink(Resource::new("https://a.example/b", "Site")),
            ContentBlock::image("no base64", "image/png"),
        ]);
        assert!(!output.is_error);
        let lines: Vec<_> = output.text.lines().collect();
        assert_eq!(
            lines,
            [
                "Done.",
                "[The user got the picture \"picture-1.png\" (image/png, 3 bytes) with this result. You cannot see it.]",
                "[The user got the file \"My plan.pdf\" (application/pdf, 2 bytes) with this result. You cannot see it.]",
                "Site: https://a.example/b",
                "[A picture could not be read.]",
            ]
        );
        let file = |name: &str, mime: &str, content: &[u8]| File {
            name: name.into(),
            mime: mime.into(),
            content: content.into(),
        };
        assert_eq!(
            output.files,
            [
                file("picture-1.png", "image/png", b"ABC"),
                file("My plan.pdf", "application/pdf", b"AB"),
            ]
        );
    }

    #[test]
    fn pictures_that_the_model_sees_need_no_note() {
        let blocks = || {
            vec![
                ContentBlock::text("Done."),
                ContentBlock::image("QUJD", "image/jpeg"),
            ]
        };
        let output = read(CallToolResult::success(blocks()), true);
        assert_eq!((output.text.as_str(), output.files.len()), ("Done.", 1));
        assert!(output.is_seen && !success(blocks()).is_seen);
    }

    #[test]
    fn a_result_always_has_text() {
        let output = success(vec![]);
        assert_eq!(output.text, "The tool has finished without a result.");
        let mut result = CallToolResult::success(vec![]);
        result.structured_content = Some(json!({"sum": 3}));
        assert_eq!(read(result, false).text, r#"{"sum":3}"#);
        let output = read(CallToolResult::error(vec![ContentBlock::text("no")]), false);
        assert_eq!(output, Output::error("no"));
    }

    #[test]
    fn long_text_is_cut_but_files_stay() {
        let output = success(vec![
            ContentBlock::text("ä".repeat(MAX_CHARS - 1)),
            ContentBlock::text("öü"),
            ContentBlock::text("more"),
            ContentBlock::image("QUJD", "image/png"),
        ]);
        let lines: Vec<_> = output.text.lines().skip(1).collect();
        assert_eq!(lines[0], "ö");
        assert!(lines[1].starts_with("[The rest is missing"), "{lines:?}");
        assert!(lines[2].starts_with("[The user got"), "{lines:?}");
        assert_eq!((lines.len(), output.files.len()), (3, 1));
    }

    #[test]
    fn names_and_types_are_harmless() {
        for (uri, expected) in [
            ("file:///a/b.xlsx", Some("b.xlsx")),
            ("plan.docx", Some("plan.docx")),
            ("x:/%2e%2e%2f%2e%2e%2fetc%2Fpasswd", Some("etcpasswd")),
            ("x:/a%0d%0ab", Some("ab")),
            ("x:/100%", Some("100%")),
            ("x:/%é", Some("%é")),
            ("x:/", None),
            ("x:/..", None),
        ] {
            assert_eq!(name_in(uri).as_deref(), expected, "{uri}");
        }
        for (mime, expected) in [
            ("text/html; charset=utf-8", "text/html"),
            ("text/a\r\nb", UNKNOWN),
            ("text", UNKNOWN),
            ("/", UNKNOWN),
        ] {
            assert_eq!(clean_mime(mime), expected);
        }
    }
}
