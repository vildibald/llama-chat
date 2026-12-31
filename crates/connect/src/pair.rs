//! Changes the code that llama-chat shows into a token for this computer.

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use url::{Host, Url};

use crate::files::{Login, plain_name};

#[derive(Deserialize)]
struct Paired {
    token: String,
}

/// The address of llama-chat without a path. Without TLS, others could read the token on the way.
fn check(url: &str) -> Result<Url> {
    let mut url = Url::parse(url).with_context(|| format!("{url:?} is not an address"))?;
    let is_local = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    if url.scheme() != "https" && !(url.scheme() == "http" && is_local) {
        bail!("the address must begin with https://");
    }
    url.set_path("/");
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

pub async fn pair(url: &str, code: &str, name: Option<String>) -> Result<Login> {
    let url = check(url)?;
    let name = name.unwrap_or_else(|| gethostname::gethostname().to_string_lossy().into_owned());
    let name = match plain_name(&name) {
        name if name.is_empty() => "computer".to_owned(),
        name => name,
    };
    let response = reqwest::Client::new()
        .post(url.join("api/computers/pair")?)
        .header("x-requested-with", "llama-chat")
        .json(&json!({"code": code, "name": name}))
        .send()
        .await
        .with_context(|| format!("cannot reach {url}"))?;
    let status = response.status();
    let body = response.bytes().await?;
    if status.is_success() {
        let Paired { token } = serde_json::from_slice(&body)
            .with_context(|| format!("{url} does not seem to be a llama-chat"))?;
        return Ok(Login {
            url: url.into(),
            token,
            name,
        });
    }
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    match body["error"].as_str() {
        Some("not-found") => bail!(
            "The code does not work. Each one works once and for 10 minutes, so get a new one in \
             llama-chat."
        ),
        Some("computer-exists") => bail!(
            "You already have a computer with the name {name:?}. Remove it in llama-chat, or choose \
             another name with --name."
        ),
        Some("too-many-computers") => {
            bail!("You have too many computers. Remove one in llama-chat.")
        }
        _ => bail!("{url} answered {status}. Is this the address of llama-chat?"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_only_travels_encrypted() {
        for (url, expected) in [
            ("https://chat.example.com", "https://chat.example.com/"),
            (
                "https://chat.example.com:1/c/x?y#z",
                "https://chat.example.com:1/",
            ),
            ("http://localhost:8070", "http://localhost:8070/"),
            ("http://127.0.0.1:8070", "http://127.0.0.1:8070/"),
            ("http://[::1]:8070", "http://[::1]:8070/"),
        ] {
            assert_eq!(check(url).unwrap().as_str(), expected);
        }
        for url in [
            "http://chat.example.com",
            "http://192.168.1.2",
            "http://localhost.example.com",
            "chat.example.com",
            "ftp://localhost",
        ] {
            assert!(check(url).is_err(), "{url}");
        }
    }
}
