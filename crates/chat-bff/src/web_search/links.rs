//! Which addresses a conversation has. Models may read only these: with an address that it makes
//! up, a model could send what it knows of the user to whoever has manipulated it.

use percent_encoding::percent_decode_str;
use url::Url;

/// What ends an address in a text for sure.
fn is_end(c: char) -> bool {
    c.is_whitespace() || c.is_control() || "<>\"`|\\^{}“”„«»".contains(c)
}

/// Can be a part of an address, or come after it.
const MAYBE_END: &[char] = &[')', ']', '\'', '*', '_', ',', ';'];

/// The same for all ways to write an address.
fn key(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let port = url.port().map(|port| format!(":{port}"));
    let path = url.path().trim_end_matches('/');
    let query = url.query().map(|query| format!("?{query}"));
    let rest = format!("{path}{}", query.unwrap_or_default());
    let rest = percent_decode_str(&rest).decode_utf8_lossy();
    format!("{host}{}{rest}", port.unwrap_or_default())
}

fn parse(text: &str) -> Option<Url> {
    let text = text.replace("&amp;", "&");
    let url = Url::parse(&text).ok()?;
    let is_web = matches!(url.scheme(), "http" | "https");
    (is_web && url.has_host()).then_some(url)
}

/// An address as a model or a user writes it, also without `https://`.
fn parse_loosely(text: &str) -> Option<Url> {
    let text = text.trim_matches(|c: char| is_end(c) || MAYBE_END.contains(&c) || c == '(');
    if text.contains("://") {
        return parse(text);
    }
    let url = parse(&format!("https://{text}"))?;
    let end = url.domain()?.rsplit_once('.')?.1;
    let is_name = end.len() > 1 && end.chars().all(char::is_alphabetic);
    is_name.then_some(url)
}

/// A place where the address can come from.
pub enum Source<'a> {
    /// Only addresses with `http://` or `https://`.
    Web(&'a str),
    /// Users also write `example.com`.
    User(&'a str),
}

/// Looks for an address that a model has given. The one in the conversation is returned, and not
/// that of the model, so that not even its spelling can carry anything.
pub fn find(given: &str, sources: &[Source<'_>]) -> Option<Url> {
    // A bracket at the end can belong to it or not.
    let wanted = [parse(given.trim()), parse_loosely(given)];
    let mut wanted = wanted.iter().flatten().map(key);
    wanted.find_map(|wanted| sources.iter().find_map(|source| find_in(source, &wanted)))
}

fn find_in(source: &Source<'_>, wanted: &str) -> Option<Url> {
    let fits = |url: Option<Url>| url.filter(|url| key(url) == wanted);
    let (text, is_user) = match source {
        Source::Web(text) => (text, false),
        Source::User(text) => (text, true),
    };
    let full = text.match_indices("http").find_map(|(at, _)| {
        let rest = &text[at..];
        if !rest.starts_with("http://") && !rest.starts_with("https://") {
            return None;
        }
        in_token(&rest[..rest.find(is_end).unwrap_or(rest.len())], fits)
    });
    let mut words = text
        .split(is_end)
        .filter(|word| is_user && !word.is_empty());
    full.or_else(|| {
        words.find_map(|word| {
            fits(parse_loosely(
                word.trim_end_matches(['.', ':', '!', '?', ')']),
            ))
        })
    })
}

/// The address at the beginning, which can have something after it.
fn in_token(token: &str, fits: impl Fn(Option<Url>) -> Option<Url>) -> Option<Url> {
    let ends = token.match_indices(MAYBE_END).map(|(at, _)| at);
    let ends = std::iter::once(token.len()).chain(ends);
    ends.into_iter().find_map(|end| {
        let part = &token[..end];
        let short = part.trim_end_matches(['.', ':', '!', '?']);
        fits(parse(part)).or_else(|| (short != part).then(|| fits(parse(short)))?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_there() {
        for (text, given, expected) in [
            (
                "See https://a.example/b.",
                "https://a.example/b",
                "https://a.example/b",
            ),
            (
                "([x](https://a.example/b?c=1&amp;d=2), y)",
                "https://a.example/b?c=1&d=2",
                "https://a.example/b?c=1&d=2",
            ),
            (
                "[Hrad](https://a.example/Hrad_(Bratislava)) a",
                "https://a.example/Hrad_(Bratislava)",
                "https://a.example/Hrad_(Bratislava)",
            ),
            (
                "https://a.example/Námestie",
                "a.example/N%C3%A1mestie/#x",
                "https://a.example/N%C3%A1mestie",
            ),
            (
                "**http://www.a.example/**",
                "https://a.example",
                "http://www.a.example/",
            ),
            (
                "'https://a.example:8443/b', ",
                "https://a.example:8443/b",
                "https://a.example:8443/b",
            ),
        ] {
            let found = find(given, &[Source::Web(text)]);
            assert_eq!(found.unwrap().as_str(), expected, "{text}");
        }
    }

    #[test]
    fn users_write_names() {
        let text = "Sum up example.com/a, please (or www.b.example).";
        for (given, expected) in [
            ("https://example.com/a", "https://example.com/a"),
            ("http://b.example/", "https://www.b.example/"),
        ] {
            let found = find(given, &[Source::User(text)]).unwrap();
            assert_eq!(found.as_str(), expected);
            assert!(find(given, &[Source::Web(text)]).is_none());
        }
    }

    #[test]
    fn nothing_is_made_up() {
        let text = "https://a.example/b?c=1 and https://a.example/ or 10.0.0.1";
        for given in [
            "https://a.example/b?c=2",
            "https://a.example/b?c=1&d=2",
            "https://a.example/b",
            "https://b.example/",
            "https://a.example:81/",
            "https://a.example/B?c=1",
            "https://secret.a.example/",
            "https://10.0.0.1/",
            "ftp://a.example/",
            "file:///etc/passwd",
            "",
            "https://",
        ] {
            let found = find(given, &[Source::Web(text), Source::User(text)]);
            assert_eq!(found, None, "{given}");
        }
    }
}
