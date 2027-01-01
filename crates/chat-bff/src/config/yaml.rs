use std::{env, fs, path::Path};

use anyhow::{Context, Result, bail};
use serde_yaml_ng::Value;

use super::Config;

/// Reads the file, fills in environment variables and rejects a config with problems.
///
/// # Errors
///
/// When the file cannot be read or is not a usable config; the message names the settings that are wrong.
pub fn load(path: &Path) -> Result<Config> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let config = parse(&text, |name| env::var(name).ok())
        .with_context(|| format!("loading {}", path.display()))?;
    let problems = config.problems();
    if !problems.is_empty() {
        bail!(
            "{} is invalid:\n  {}",
            path.display(),
            problems.join("\n  ")
        );
    }
    Ok(config)
}

fn parse(text: &str, env: impl Fn(&str) -> Option<String>) -> Result<Config> {
    let mut value: Value = serde_yaml_ng::from_str(text)?;
    substitute(&mut value, &env)?;
    // Adds the name of the setting to errors, such as `server.listen: invalid socket address`.
    Ok(serde_path_to_error::deserialize(value)?)
}

/// Works on parsed strings rather than on the text, so a variable's content cannot change the
/// structure of the file, and `${…}` in a comment is ignored.
fn substitute(value: &mut Value, env: &impl Fn(&str) -> Option<String>) -> Result<()> {
    match value {
        Value::String(text) => *text = expand(text, env)?,
        Value::Sequence(items) => {
            for item in items {
                substitute(item, env)?;
            }
        }
        Value::Mapping(entries) => {
            for (_, entry) in entries.iter_mut() {
                substitute(entry, env)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn expand(text: &str, env: &impl Fn(&str) -> Option<String>) -> Result<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        out.push_str(before);
        let (reference, tail) = after
            .split_once('}')
            .with_context(|| format!("unclosed ${{ in {text:?}"))?;
        let (name, default) = match reference.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (reference, None),
        };
        // As in a shell, `:-` also replaces an empty variable.
        let value = env(name).filter(|v| default.is_none() || !v.is_empty());
        match (&value, default) {
            (Some(value), _) => out.push_str(value),
            (None, Some(default)) => out.push_str(default),
            (None, None) => bail!("environment variable {name} is not set"),
        }
        rest = tail;
    }
    out.push_str(rest);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LogFormat;

    fn env(name: &str) -> Option<String> {
        match name {
            "SET" => Some("value".into()),
            "EMPTY" => Some(String::new()),
            "TRICKY" => Some("a: b # ${SET}".into()),
            _ => None,
        }
    }

    #[test]
    fn expands_variables() {
        for (input, expected) in [
            ("plain", "plain"),
            ("${SET}", "value"),
            ("a-${SET}-${SET}-b", "a-value-value-b"),
            ("${MISSING:-fallback}", "fallback"),
            ("${MISSING:-}", ""),
            ("${EMPTY:-fallback}", "fallback"),
            ("${EMPTY}", ""),
            ("${SET:-fallback}", "value"),
            ("${TRICKY}", "a: b # ${SET}"),
            ("$SET", "$SET"),
        ] {
            assert_eq!(expand(input, &env).unwrap(), expected, "{input}");
        }
    }

    #[test]
    fn reports_missing_and_unclosed_variables() {
        let missing = expand("${MISSING}", &env).unwrap_err();
        assert_eq!(
            missing.to_string(),
            "environment variable MISSING is not set"
        );
        assert!(expand("${SET", &env).is_err());
    }

    const SECRET: &str = "MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=";

    #[test]
    fn the_example_file_is_valid() {
        let config = parse(include_str!("../../../../config.example.yaml"), |name| {
            (name == "LLAMA_CHAT_SECRET").then(|| SECRET.to_owned())
        })
        .unwrap();
        assert_eq!(config.problems(), Vec::<String>::new());
        // It shows the defaults.
        let defaults = parse(
            &format!("security: {{secret: {SECRET}}}\nllama_lb: {{url: 'http://127.0.0.1:8080'}}"),
            |_| None,
        )
        .unwrap();
        assert_eq!(config, defaults);
    }

    #[test]
    fn fills_in_defaults() {
        let config = parse("security: {secret: x}\nllama_lb: {url: x}", |_| None).unwrap();
        assert_eq!(config.server.listen, "0.0.0.0:8070".parse().unwrap());
        assert_eq!(config.server.log_format, LogFormat::Json);
        assert_eq!(config.database.path, Path::new("/data/llama-chat.sqlite"));
    }

    #[test]
    fn rejects_unknown_fields_and_a_missing_secret() {
        for (text, expected) in [
            ("security: {secret: x}\nserver: {typo: 1}", "typo"),
            ("security: {secret: x}\ntypo: {}", "typo"),
            (
                "security: {secret: x}\nserver: {log_format: xml}",
                "server.log_format: ",
            ),
            ("server: {}", "security"),
            ("security: {secret: x}", "llama_lb"),
            ("security: {}", "secret"),
            (
                "security: {secret: x}\nserver: {listen: here}",
                "server.listen: ",
            ),
        ] {
            let error = parse(text, |_| None).unwrap_err().to_string();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }

    #[test]
    fn load_names_the_file_and_every_problem() {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(
            file.path(),
            "security: {secret: x}\nllama_lb: {url: x}\ndatabase: {path: ''}",
        )
        .unwrap();
        let error = load(file.path()).unwrap_err().to_string();
        for part in [
            file.path().to_str().unwrap(),
            "security.secret: not valid base64",
            "database.path",
        ] {
            assert!(error.contains(part), "{error}");
        }
        assert!(load(Path::new("/nonexistent.yaml")).is_err());
    }

    #[test]
    fn a_short_secret_is_a_problem() {
        let config = parse(
            "security: {secret: c2hvcnQ=}\nllama_lb: {url: 'http://a'}",
            |_| None,
        )
        .unwrap();
        assert_eq!(
            config.problems(),
            ["security.secret: needs at least 32 bytes, has 5"]
        );
    }

    #[test]
    fn checks_the_settings_of_the_login() {
        let problems = |public_url: &str, rest: &str| {
            let text = format!(
                "server: {{public_url: {public_url}}}\nsecurity: {{secret: {SECRET}}}\n{rest}"
            );
            parse(&text, |_| None).unwrap().problems()
        };
        let good = "llama_lb: {url: 'http://llama-lb:8080'}";
        let oidc = format!(
            "{good}\noidc: {{issuer: 'https://auth.example/auth/v1/', client_id: a, client_secret: b}}"
        );
        for url in ["https://chat.example", "http://localhost:8070/"] {
            assert_eq!(problems(url, &oidc), Vec::<String>::new());
        }
        for (url, rest, expected) in [
            (
                "null",
                oidc.as_str(),
                "server.public_url: needed for oidc, which sends users back there",
            ),
            (
                "http://chat.example",
                &oidc,
                "server.public_url: must be an https URL, except on this machine",
            ),
            (
                "https://chat.example/chat",
                &oidc,
                "server.public_url: must not have a path",
            ),
            (
                "https://chat.example",
                &oidc.replace("https:", "http:"),
                "oidc.issuer: must be an https URL, except on this machine",
            ),
            (
                "https://chat.example",
                &oidc.replace("client_secret: b", "client_secret: ''"),
                "oidc.client_secret: must not be empty",
            ),
            (
                "null",
                "llama_lb: {url: 'ftp://a'}",
                "llama_lb.url: must be an http or https URL",
            ),
        ] {
            assert_eq!(problems(url, rest), [expected]);
        }
    }

    #[test]
    fn checks_the_mcp_servers() {
        let config = |servers: &str| {
            let text = format!(
                "security: {{secret: {SECRET}}}\nllama_lb: {{url: 'http://a'}}\nmcp_servers: {servers}"
            );
            parse(&text, |_| None).unwrap()
        };
        let good =
            config("{my-docs: {url: 'http://a/mcp', headers: {Authorization: Bearer 0123456789}}}");
        assert_eq!(good.problems(), Vec::<String>::new());
        let server = &good.mcp_servers["my-docs"];
        assert_eq!((server.timeout_secs, server.enabled), (60, true));
        let shown = serde_yaml_ng::to_string(&good).unwrap();
        assert!(
            shown.contains("****6789") && !shown.contains("Bearer"),
            "{shown}"
        );
        for (servers, expected) in [
            (
                "{My_docs: {url: 'http://a'}}",
                "mcp_servers.My_docs: a name has 1 to 20 characters: a-z, 0-9 and -",
            ),
            (
                "{media: {url: 'http://a'}}",
                "mcp_servers.media: this name belongs to the built-in tools, choose another",
            ),
            (
                "{skills: {url: 'http://a'}}",
                "mcp_servers.skills: this name belongs to the built-in tools, choose another",
            ),
            (
                "{memory: {url: 'http://a'}}",
                "mcp_servers.memory: this name belongs to the built-in tools, choose another",
            ),
            (
                "{web: {url: 'http://a'}}",
                "mcp_servers.web: this name belongs to the built-in tools, choose another",
            ),
            (
                "{a: {url: 'stdio://a'}}",
                "mcp_servers.a.url: must be an http or https URL",
            ),
            (
                "{a: {url: 'http://a', timeout_secs: 0}}",
                "mcp_servers.a.timeout_secs: must be at least 1",
            ),
            (
                "{a: {url: 'http://a', headers: {'a b': c}}}",
                "mcp_servers.a.headers: \"a b\" is not a valid name",
            ),
            (
                "{a: {url: 'http://a', headers: {b: \"secret\\n\"}}}",
                "mcp_servers.a.headers.b: not a valid value",
            ),
        ] {
            assert_eq!(config(servers).problems(), [expected]);
        }
    }

    #[test]
    fn checks_the_web() {
        let config = |web: &str| {
            let text = format!(
                "security: {{secret: {SECRET}}}\nllama_lb: {{url: 'http://a'}}\nweb: {web}"
            );
            parse(&text, |_| None).unwrap()
        };
        // Unset variables leave empty values.
        let off = config("{searxng_url: '', exa_api_key: ''}");
        assert!(!off.web.is_on() && off.problems().is_empty());
        let good = config(
            "{searxng_url: 'http://searxng:8080', exa_api_key: 0123456789abcdef, \
             private_hosts: ['wiki.lan:8080', '[::1]:80']}",
        );
        assert!(good.web.is_on());
        assert_eq!(good.problems(), Vec::<String>::new());
        assert!(!format!("{good:?}").contains("0123456789"));
        for (value, is_on) in [
            ("true", true),
            ("'true'", true),
            ("'false'", false),
            ("''", false),
        ] {
            let browser = config(&format!("{{exa_in_browser: {value}}}"));
            assert_eq!(browser.web.is_on(), is_on, "{value}");
            assert_eq!(browser.problems(), Vec::<String>::new());
        }
        for (web, expected) in [
            (
                "{exa_in_browser: true, exa_browser_url: 'http://mcp.exa.ai/mcp'}",
                "web.exa_browser_url: must be an https URL, except on this machine",
            ),
            (
                "{searxng_url: searxng}",
                "web.searxng_url: relative URL without a base",
            ),
            (
                "{exa_api_key: a, exa_url: 'http://api.exa.ai'}",
                "web.exa_url: must be an https URL, except on this machine",
            ),
            (
                "{exa_api_key: \"a\\n\"}",
                "web.exa_api_key: not a valid value",
            ),
            (
                "{private_hosts: [wiki.lan]}",
                "web.private_hosts: \"wiki.lan\" must be a host with its port, such as wiki.lan:443",
            ),
            (
                "{private_hosts: ['http://wiki.lan:80']}",
                "web.private_hosts: \"http://wiki.lan:80\" must be a host with its port, such as wiki.lan:443",
            ),
        ] {
            assert_eq!(config(web).problems(), [expected]);
        }
    }
}
