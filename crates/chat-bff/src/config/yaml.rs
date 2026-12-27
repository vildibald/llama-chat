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
        let defaults = parse(&format!("security: {{secret: {SECRET}}}"), |_| None).unwrap();
        assert_eq!(config, defaults);
    }

    #[test]
    fn fills_in_defaults() {
        let config = parse("security: {secret: x}", |_| None).unwrap();
        assert_eq!(config.server.listen, "0.0.0.0:8090".parse().unwrap());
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
        fs::write(file.path(), "security: {secret: x}\ndatabase: {path: ''}").unwrap();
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
        let config = parse("security: {secret: c2hvcnQ=}", |_| None).unwrap();
        assert_eq!(
            config.problems(),
            ["security.secret: needs at least 32 bytes, has 5"]
        );
    }
}
