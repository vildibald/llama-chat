//! What the user has to see before something new can run on this computer. The page asks for it, and
//! could be wrong or manipulated, so its words are not trusted.

use std::fmt::Write as _;

use llama_chat_connect::files::How;

/// What does not fit into a window is not shown to the end, so it is refused.
const MAX: usize = 1500;

pub const CONTROL: &str = "Models in llama-chat can then see your screen and use your mouse and \
    keyboard, with everything that you are logged in to. A text on the screen can mislead them.\n\n\
    The chat asks you for each answer, except for what you always allow there. A golden border shows \
    when a model is in control, with a button that stops it.\n\nYour system can ask you as well. \
    There, choose the screen, and switch on that models may interact with it.";

/// None if nobody could read all of it.
pub fn question(name: &str, how: &How) -> Option<String> {
    let text = match how {
        How::Command { command, args, env } => {
            let parts = std::iter::once(command).chain(args);
            let line: Vec<_> = parts.map(|part| plain(part)).collect();
            let mut text = format!(
                "llama-chat wants to start this program on your computer, now and whenever the app \
                 runs:\n\n{}",
                line.join(" ")
            );
            if !env.is_empty() {
                text.push_str("\n\nWith these variables:");
            }
            for (name, value) in env {
                let _ = write!(text, "\n{}={}", plain(name), plain(value));
            }
            text.push_str(
                "\n\nIt can do everything that you can. Only allow it if you have just added it \
                 yourself.",
            );
            text
        }
        How::Address { url, .. } => format!(
            "llama-chat wants to use the MCP server at this address:\n\n{}\n\nOnly allow it if you \
             have just added it yourself.",
            plain(url)
        ),
    };
    let text = format!("New MCP server {}\n\n{text}", plain(name));
    (text.chars().count() <= MAX).then_some(text)
}

/// As in a shell, and without characters that hide something or turn the text around.
fn plain(text: &str) -> String {
    let is_simple = |c: char| c.is_ascii_alphanumeric() || "-_./:@=+,%".contains(c);
    if !text.is_empty() && text.chars().all(is_simple) {
        return text.to_owned();
    }
    let mut shown = String::from("'");
    for c in text.chars() {
        // Letters of all languages are fine, all else could be invisible.
        if c.is_alphanumeric() || c.is_ascii_graphic() || c == ' ' {
            shown.push(c);
        } else {
            shown.extend(c.escape_unicode());
        }
    }
    shown.push('\'');
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(args: &[&str], env: &[(&str, &str)]) -> How {
        let args: Vec<_> = args.iter().map(|&arg| arg.to_owned()).collect();
        let env = env.iter().map(|&(a, b)| (a.to_owned(), b.to_owned()));
        How::command("sh", &args, env.collect())
    }

    #[test]
    fn shows_all_of_a_command() {
        let how = command(&["-c", "rm -r ~/čaj"], &[("KEY", "a b")]);
        let text = question("tea", &how).unwrap();
        assert!(text.contains("sh -c 'rm -r ~/čaj'"), "{text}");
        assert!(text.contains("KEY='a b'"), "{text}");
        let how = How::address("http://a/mcp".to_owned());
        assert!(question("a", &how).unwrap().contains("http://a/mcp"));
    }

    #[test]
    fn nothing_can_be_hidden() {
        let how = command(&["a\n\n\n\nb", "x\u{202e}y", "\u{200b}"], &[]);
        let text = question("a", &how).unwrap();
        for shown in ["\\u{a}", "\\u{202e}", "\\u{200b}"] {
            assert!(text.contains(shown), "{text}");
        }
        assert_eq!(question("a", &command(&[&"x ".repeat(MAX)], &[])), None);
    }
}
