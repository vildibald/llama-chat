//! Turns a web page into Markdown. This happens in a process of its own, because a page with
//! thousands of nested elements can use up the stack, which would end the whole server.

use std::{
    collections::HashSet,
    io::{self, Read as _},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use dom_smoothie::{
    Config, Readability,
    dom_query::{Document, Selection},
};
use rustix::process::{Resource, Rlimit, setrlimit};
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncWriteExt as _, process::Command, time::timeout};
use url::Url;

/// The subcommand of this program that does it.
pub const COMMAND: &str = "read-page";
const TIME: Duration = Duration::from_secs(10);
const CPU_SECS: u64 = 10;
const MEMORY: u64 = 1 << 30;
const MAX_CHARS: usize = 1_000_000;

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub title: String,
    pub text: String,
}

/// Runs [`main`] in another process.
pub async fn read(url: &Url, html: &str) -> Result<Page> {
    let mut child = Command::new(program()?)
        .arg(COMMAND)
        .arg(url.as_str())
        // It has no use for the secrets in there.
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context("starting the process for a page")?;
    let mut stdin = child.stdin.take().context("no way to send the page")?;
    let work = async {
        let send = async {
            // Fails if the process has ended, which its status tells.
            let _ = stdin.write_all(html.as_bytes()).await;
            drop(stdin);
        };
        let (output, ()) = tokio::join!(child.wait_with_output(), send);
        output
    };
    let output = timeout(TIME, work).await.context("it takes too long")??;
    if !output.status.success() {
        bail!("the process for a page ended with {}", output.status);
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[cfg(not(test))]
fn program() -> Result<PathBuf> {
    std::env::current_exe().context("finding this program")
}

/// Cargo builds it for `tests/page.rs`, before any test runs.
#[cfg(test)]
fn program() -> Result<PathBuf> {
    let test = std::env::current_exe()?;
    // How deep the test is in the target folder depends on the version of Cargo.
    let programs = test.ancestors().map(|folder| folder.join("chat-bff"));
    let mut programs = programs.filter(|program| program.is_file());
    programs.next().context("run the tests without --lib once")
}

/// Reads HTML from stdin and writes a [`Page`] as JSON to stdout.
pub fn main(url: &str) -> Result<()> {
    for (resource, limit) in [(Resource::Data, MEMORY), (Resource::Cpu, CPU_SECS)] {
        let limit = Rlimit {
            current: Some(limit),
            maximum: Some(limit),
        };
        setrlimit(resource, limit).context("setting a limit")?;
    }
    let mut html = String::new();
    io::stdin().read_to_string(&mut html)?;
    let page = extract(&Url::parse(url)?, &html);
    serde_json::to_writer(io::stdout(), &page)?;
    Ok(())
}

fn extract(url: &Url, html: &str) -> Page {
    let whole = Document::from(html);
    let base = whole.select("base[href]").attr("href");
    let base = base.and_then(|base| url.join(&base).ok());
    let base = base.as_ref().unwrap_or(url);
    let mut title = whole.select("title").first().text().trim().to_owned();
    // Those of an overview are too much, and mostly the same on each page.
    whole.select("nav, footer").remove();
    let whole = markdown(&whole.select("body"), url, base);

    let config = Config {
        strict_visibility: true,
        ..Config::default()
    };
    let main = Readability::new(html, Some(base.as_str()), Some(config));
    let main = main.and_then(Readability::extract).ok().map(|main| {
        if !main.metadata.title.trim().is_empty() {
            main.metadata.title.trim().clone_into(&mut title);
        }
        markdown(&main.selection(), url, base)
    });
    // On an overview, such as the first page of a newspaper, it finds only one of many parts.
    let is_most = |main: &String| main.len() >= 200 && main.len() * 10 >= whole.len();
    let text = main.filter(is_most).unwrap_or(whole);
    Page {
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        text: text.chars().take(MAX_CHARS).collect(),
    }
}

/// Without what only costs room: pictures, and links that lead nowhere new.
fn markdown(part: &Selection, url: &Url, base: &Url) -> String {
    let useless = "script, style, template, img, picture, svg, canvas, video, audio, iframe, \
                   object, button, input, select, textarea";
    part.select(useless).remove();
    let page = without_fragment(url.clone());
    let mut known = HashSet::from([page]);
    for link in part.select("a").nodes() {
        let target = link.attr("href").and_then(|href| base.join(&href).ok());
        let target = target.filter(|target| matches!(target.scheme(), "http" | "https"));
        let is_named = !link.text().trim().is_empty();
        match target.map(without_fragment) {
            Some(target) if is_named && known.insert(target.clone()) => {
                link.set_attr("href", target.as_str());
                link.remove_attr("title");
            }
            _ => link.rename("span"),
        }
    }
    let nodes = part.nodes().iter();
    let text: Vec<_> = nodes.map(|node| node.md(None).to_string()).collect();
    // Also in addresses, which models then copy.
    text.join("\n\n").trim().replace("&amp;", "&")
}

fn without_fragment(mut url: Url) -> Url {
    url.set_fragment(None);
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(html: &str) -> Page {
        extract(&Url::parse("https://a.example/b/c?d=1").unwrap(), html)
    }

    #[test]
    fn finds_the_main_text() {
        let text = "This sentence is long enough, and it has commas, for an article. ".repeat(8);
        let page = read(&format!(
            "<title>Site</title><nav><a href=/>Home</a></nav><article><h1>Head</h1>\
             <p>{text}</p><img src=x.png alt=picture><script>alert(1)</script>\
             <p>{text}<a href='../x?a=1&amp;b=2#part' title=Tip>more</a> <a href='/x?a=1&b=2'>again</a> \
             <a href=#top>up</a> <a href='javascript:x()'>run</a></p>\
             <pre><code>a\n  b</code></pre><table><tr><th>A<th>B<tr><td>1<td>2</table>\
             </article><footer>Imprint</footer>"
        ));
        assert!(page.title == "Site" || page.title == "Head", "{page:?}");
        for part in [
            "[more](https://a.example/x?a=1&b=2)",
            "again up run",
            "a\n  b",
            "| 1 | 2 |",
        ] {
            assert!(page.text.contains(part), "{part}: {}", page.text);
        }
        for part in ["Home", "Imprint", "alert", "picture", "Tip", "#top"] {
            assert!(!page.text.contains(part), "{part}: {}", page.text);
        }
    }

    #[test]
    fn an_overview_stays_whole() {
        let entries: String = (0..100)
            .map(|i| format!("<li><a href=/{i}>Entry {i}</a>"))
            .collect::<Vec<_>>()
            .concat();
        let page = read(&format!("<ul>{entries}</ul>"));
        assert!(page.text.contains("[Entry 0](https://a.example/0)"));
        assert!(page.text.contains("[Entry 99](https://a.example/99)"));
        let page = read("<base href='https://b.example/x/'><p><a href=y>Short</a></p>");
        assert_eq!(page.text, "[Short](https://b.example/x/y)");
        assert_eq!(read(""), Page::default());
    }
}
