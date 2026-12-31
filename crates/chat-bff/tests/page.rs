//! The process that reads web pages, with pages that want to harm it.

use std::{
    io::Write as _,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

fn read(html: String) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_chat-bff"))
        .args(["read-page", "https://a.example/"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // It may end before it has read everything.
    let sender = thread::spawn(move || drop(stdin.write_all(html.as_bytes())));
    let output = child.wait_with_output().unwrap();
    sender.join().unwrap();
    output
}

#[test]
fn reads_a_page_without_a_config() {
    let output = read("<title>A</title><p>Text</p>".into());
    assert!(output.status.success());
    assert_eq!(output.stdout, br#"{"title":"A","text":"Text"}"#);
}

#[test]
fn ends_at_a_harmful_page() {
    let begun = Instant::now();
    let pages = [
        "<div>".repeat(200_000) + "x",
        "<b><i>".repeat(100_000) + &"<p>x".repeat(1000),
        "<table>".repeat(100_000),
    ];
    let running = pages.map(|page| thread::spawn(|| read(page)));
    for page in running {
        // Whether it can be read does not matter, but it has to end.
        page.join().unwrap();
    }
    assert!(begun.elapsed() < Duration::from_secs(40));
}
