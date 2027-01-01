//! The search services, in their order: Exa from the browser of the user, `SearXNG`, and Exa with a key.

use std::{collections::HashSet, time::Duration};

use anyhow::{Context, Result, bail};
use reqwest::{Client, StatusCode, redirect::Policy};
use serde_json::{Value, json};

use super::browser::{Browser, OpenPage};
use crate::config::{self, Secret};

const TIME: Duration = Duration::from_secs(20);
pub const MAX_HITS: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    /// When it was published, such as `2026-12-31`.
    pub day: Option<String>,
    pub text: String,
}

/// How old results may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Day,
    Month,
    Year,
}

impl Age {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "day" => Some(Self::Day),
            "month" => Some(Self::Month),
            "year" => Some(Self::Year),
            _ => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub const fn days(self) -> u32 {
        match self {
            Self::Day => 1,
            Self::Month => 31,
            Self::Year => 366,
        }
    }
}

struct Exa {
    url: String,
    key: Secret,
}

pub struct Engines {
    http: Client,
    searxng: Option<String>,
    pub browser: Option<Browser>,
    exa: Option<Exa>,
}

impl Engines {
    pub fn new(config: &config::Web) -> Result<Self> {
        let trim = |url: &str| url.trim_end_matches('/').to_owned();
        Ok(Self {
            http: Client::builder()
                .timeout(TIME)
                // The key and the words are for the configured server only.
                .redirect(Policy::none())
                .build()
                .context("creating the HTTP client for searches")?,
            searxng: config.searxng().map(trim),
            browser: config
                .exa_in_browser
                .then(|| Browser::new(&config.exa_browser_url)),
            exa: config.exa().map(|key| Exa {
                url: trim(&config.exa_url),
                key: key.clone(),
            }),
        })
    }

    /// `since` is the first day that `age` allows. None if no service works. The
    /// next one is asked if one fails or finds nothing good.
    pub async fn search(
        &self,
        page: &OpenPage<'_>,
        words: &str,
        age: Option<(Age, &str)>,
    ) -> Option<Vec<Hit>> {
        let since = age.map(|(_, since)| since);
        let mut found = None;
        if let Some(browser) = &self.browser {
            match ask_browser(browser, page, words, since).await {
                Ok(hits) if hits.is_empty() => found = Some(hits),
                Ok(hits) => return Some(hits),
                Err(error) => tracing::warn!("Exa does not work in the browser: {error:#}"),
            }
        }
        if let Some(url) = &self.searxng {
            match self.ask_searxng(url, words, age.map(|(age, _)| age)).await {
                Ok((hits, is_good)) if is_good => return Some(hits),
                Ok((hits, _)) => found = Some(hits),
                Err(error) => tracing::warn!("SearXNG does not work: {error:#}"),
            }
        }
        if let Some(exa) = &self.exa {
            match self.ask_exa(exa, words, since).await {
                Ok(hits) if hits.is_empty() && found.is_some() => {}
                Ok(hits) => found = Some(hits),
                Err(error) => tracing::warn!("Exa does not work: {error:#}"),
            }
        }
        found
    }

    /// The results, and whether another service is not worth asking.
    async fn ask_searxng(
        &self,
        url: &str,
        words: &str,
        age: Option<Age>,
    ) -> Result<(Vec<Hit>, bool)> {
        let mut form = vec![("q", words), ("format", "json")];
        form.extend(age.map(|age| ("time_range", age.name())));
        // Not in the address, which can end up in logs.
        let body = form_body(&form);
        let request = self.http.post(format!("{url}/search")).body(body);
        let request = request.header("content-type", "application/x-www-form-urlencoded");
        let response = request.send().await?;
        if response.status() == StatusCode::FORBIDDEN {
            bail!("it refuses JSON, which search.formats in its settings has to contain");
        }
        let answer: Value = response.error_for_status()?.json().await?;
        let hits = read(&answer, |result| {
            text(&result["content"]).unwrap_or_default()
        });
        let failed = &answer["unresponsive_engines"];
        let is_failing = failed.as_array().is_some_and(|failed| !failed.is_empty());
        if hits.is_empty() && is_failing {
            bail!("its search engines fail: {failed}");
        }
        // The best ones refuse a server first. What the last one finds is often poor.
        let results = answer["results"].as_array().into_iter().flatten();
        let engines = results.filter_map(|result| result["engines"].as_array());
        let engines: HashSet<_> = engines.flatten().filter_map(Value::as_str).collect();
        let is_good = !(hits.is_empty() || is_failing && engines.len() < 2);
        Ok((hits, is_good))
    }

    async fn ask_exa(&self, exa: &Exa, words: &str, since: Option<&str>) -> Result<Vec<Hit>> {
        let mut body = json!({
            "query": words, "type": "auto", "numResults": MAX_HITS,
            "contents": {"highlights": true},
        });
        if let Some(since) = since {
            body["startPublishedDate"] = format!("{since}T00:00:00.000Z").into();
        }
        let request = self.http.post(format!("{}/search", exa.url)).json(&body);
        let response = request.header("x-api-key", exa.key.expose()).send().await?;
        let status = response.status();
        if !status.is_success() {
            let answer: Value = response.json().await.unwrap_or_default();
            let reason = answer["error"].as_str().unwrap_or_default();
            match status {
                StatusCode::PAYMENT_REQUIRED => bail!("its credits are used up: {reason}"),
                StatusCode::UNAUTHORIZED => bail!("it refuses web.exa_api_key: {reason}"),
                _ => bail!("status {status}: {reason}"),
            }
        }
        let answer: Value = response.json().await?;
        Ok(read_exa(&answer))
    }
}

async fn ask_browser(
    browser: &Browser,
    page: &OpenPage<'_>,
    words: &str,
    since: Option<&str>,
) -> Result<Vec<Hit>> {
    let mut search = json!({
        "query": words, "type": "auto", "numResults": MAX_HITS, "enableHighlights": true,
    });
    if let Some(since) = since {
        search["startPublishedDate"] = since.into();
    }
    Ok(read_exa(&browser.search(page, search).await?))
}

fn read_exa(answer: &Value) -> Vec<Hit> {
    read(answer, |result| {
        let parts = result["highlights"].as_array().into_iter().flatten();
        let parts: Vec<_> = parts.filter_map(text).collect();
        parts.join(" … ")
    })
}

fn form_body(form: &[(&str, &str)]) -> String {
    let mut body = url::form_urlencoded::Serializer::new(String::new());
    body.extend_pairs(form).finish()
}

/// Both services have the results in the same place.
fn read(answer: &Value, content: impl Fn(&Value) -> String) -> Vec<Hit> {
    let results = answer["results"].as_array().into_iter().flatten();
    let hits = results.filter_map(|result| {
        let url = result["url"].as_str()?;
        let is_web = url.starts_with("http://") || url.starts_with("https://");
        let day = result["publishedDate"].as_str();
        is_web.then(|| Hit {
            title: text(&result["title"]).unwrap_or_else(|| url.to_owned()),
            url: url.to_owned(),
            day: day.and_then(|day| day.get(..10)).map(str::to_owned),
            text: content(result),
        })
    });
    hits.take(MAX_HITS).collect()
}

/// In one line. None if it is empty.
fn text(value: &Value) -> Option<String> {
    let words: Vec<_> = value.as_str()?.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}
