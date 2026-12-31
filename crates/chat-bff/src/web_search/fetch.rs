//! Loads pages from the web, but nothing from the network of the server: a manipulated page could
//! make the model ask for addresses there.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use reqwest::{
    Client, Response, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{CONTENT_ENCODING, CONTENT_TYPE, LOCATION},
    redirect::Policy,
};
use url::{Host, Url};

/// Some sites refuse programs without `Mozilla` in the name.
const AGENT: &str = "Mozilla/5.0 (compatible; llama-chat)";
const TIME: Duration = Duration::from_secs(20);
const MAX_REDIRECTS: usize = 5;
pub const MAX_PAGE: usize = 5 << 20;
pub const MAX_PDF: usize = 20 << 20;

const PRIVATE: &str = "It is not on the public internet. Do not try other ways to reach it.";

pub struct Fetcher {
    /// Reaches only public addresses.
    public: Client,
    /// For the hosts that the operator allows.
    any: Client,
    allowed: Vec<String>,
}

pub struct Loaded {
    /// After all redirects.
    pub url: Url,
    /// In lower case, without parameters.
    pub mime: String,
    pub charset: Option<String>,
    pub content: Vec<u8>,
}

impl Fetcher {
    /// `allowed` are hosts with their port that need not be public.
    pub fn new(allowed: &[String]) -> Result<Self> {
        let client = || {
            Client::builder()
                .user_agent(AGENT)
                .timeout(TIME)
                // Each address is checked before.
                .redirect(Policy::none())
                // It would look up the names itself.
                .no_proxy()
        };
        Ok(Self {
            public: client()
                .dns_resolver(Arc::new(OnlyPublic))
                .build()
                .context("creating the HTTP client for pages")?,
            any: client()
                .build()
                .context("creating the HTTP client for allowed hosts")?,
            allowed: allowed.iter().map(|host| host.to_lowercase()).collect(),
        })
    }

    /// Loads a page, or says for the model why not.
    pub async fn load(&self, mut url: Url) -> Result<Loaded, String> {
        for _ in 0..=MAX_REDIRECTS {
            let client = self.client_for(&url)?;
            let sent = client.get(url.clone()).send().await;
            let response = sent.map_err(|error| explain(&error))?;
            if !response.status().is_redirection() {
                return read(url, response).await;
            }
            let target = response.headers().get(LOCATION);
            let target = target.and_then(|target| str::from_utf8(target.as_bytes()).ok());
            let target = target.and_then(|target| url.join(target).ok());
            url = target.ok_or("The site sends to an address that is not valid.")?;
        }
        Err("The site sends from one address to the next without an end.".to_owned())
    }

    fn client_for(&self, url: &Url) -> Result<&Client, String> {
        let refused = |reason: &str| Err(format!("The page cannot be read. {reason}"));
        let (Some(host), Some(port)) = (url.host(), url.port_or_known_default()) else {
            return refused("This is no address of a web page.");
        };
        if !matches!(url.scheme(), "http" | "https") {
            return refused("Only http and https are possible.");
        }
        if !url.username().is_empty() || url.password().is_some() {
            return refused("The address contains a name or password.");
        }
        if self.allowed.contains(&format!("{host}:{port}")) {
            return Ok(&self.any);
        }
        // Names are checked when they are looked up.
        let ip = match host {
            Host::Domain(_) => None,
            Host::Ipv4(ip) => Some(IpAddr::V4(ip)),
            Host::Ipv6(ip) => Some(IpAddr::V6(ip)),
        };
        if ip.is_some_and(|ip| !is_public(ip)) {
            return refused(PRIVATE);
        }
        if url.port().is_some() {
            return refused("Only the usual ports are possible.");
        }
        Ok(&self.public)
    }
}

async fn read(url: Url, mut response: Response) -> Result<Loaded, String> {
    let status = response.status();
    if !status.is_success() {
        let reason = match status {
            StatusCode::NOT_FOUND | StatusCode::GONE => "It does not exist.",
            StatusCode::UNAUTHORIZED => "It needs a login.",
            StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => {
                "The site does not let programs read it."
            }
            _ => "The site has a problem.",
        };
        return Err(format!(
            "The page cannot be read (status {}). {reason} Use another one.",
            status.as_u16()
        ));
    }
    let header = |name| {
        let value = response.headers().get(name)?;
        Some(value.to_str().ok()?.to_lowercase())
    };
    if header(CONTENT_ENCODING).is_some_and(|encoding| encoding != "identity") {
        return Err("The page is compressed, which was not asked for.".to_owned());
    }
    let kind = header(CONTENT_TYPE).unwrap_or_default();
    let mut parts = kind.split(';').map(str::trim);
    let mime = parts.next().unwrap_or_default().to_owned();
    let charset = parts.find_map(|part| part.strip_prefix("charset="));
    let charset = charset.map(|name| name.trim_matches(['"', '\'']).to_owned());
    if ["image/", "video/", "audio/", "font/"]
        .iter()
        .any(|kind| mime.starts_with(kind))
    {
        return Err(format!("This is no page, but a file of the type {mime}."));
    }
    let mut content = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| explain(&error))? {
        content.extend_from_slice(&chunk);
        let limit = if content.starts_with(b"%PDF-") {
            MAX_PDF
        } else {
            MAX_PAGE
        };
        if content.len() > limit {
            return Err(format!(
                "The page is too large. At most {} MB can be read.",
                limit >> 20
            ));
        }
    }
    Ok(Loaded {
        url,
        mime,
        charset,
        content,
    })
}

fn explain(error: &reqwest::Error) -> String {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if error.is::<NotPublic>() {
            return format!("The page cannot be read. {PRIVATE}");
        }
        cause = error.source();
    }
    let reason = if error.is_timeout() {
        "The site takes too long."
    } else if error.is_connect() {
        "The site cannot be reached."
    } else {
        "The connection broke off."
    };
    format!("The page cannot be read. {reason} Use another one.")
}

#[derive(Debug)]
struct NotPublic;

impl std::fmt::Display for NotPublic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("not a public address")
    }
}

impl std::error::Error for NotPublic {}

/// Looks up names. The connection goes to what it returns, so a name cannot lead elsewhere after
/// the check.
struct OnlyPublic;

impl Resolve for OnlyPublic {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<SocketAddr> = found.filter(|found| is_public(found.ip())).collect();
            if public.is_empty() {
                return Err(NotPublic.into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// `IpAddr::is_global` is not stable yet.
/// <https://www.iana.org/assignments/iana-ipv4-special-registry> and the one for IPv6.
const fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

const fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        // Carriers, and VPNs such as Tailscale.
        || a == 100 && b & 0xc0 == 64
        || a == 192 && b == 0 && c == 0
        || a == 192 && b == 88 && c == 99
        // Measurements.
        || a == 198 && b & 0xfe == 18
        // Multicast, reserved and broadcast.
        || a >= 224)
}

/// Only what is given out to networks. Outside of this are also the forms that contain an address
/// of IPv4, except for the two below.
const fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    a & 0xe000 == 0x2000
        // Protocols, with Teredo.
        && !(a == 0x2001 && b < 0x200)
        && !(a == 0x2001 && b == 0xdb8)
        // 6to4.
        && a != 0x2002
        // Documentation.
        && !(a == 0x3fff && b < 0x1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_public_addresses() {
        for ip in [
            "1.1.1.1",
            "100.63.0.1",
            "100.128.0.1",
            "172.15.0.1",
            "172.32.0.1",
            "192.0.1.1",
            "198.17.0.1",
            "223.255.255.254",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
        ] {
            assert!(is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "0.0.0.0",
            "10.1.2.3",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.1.1",
            "198.19.0.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:1.1.1.1",
            "::7f00:1",
            "64:ff9b::a00:1",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "ff02::1",
            "2001::1",
            "2001:db8::1",
            "2002:7f00:1::",
            "3fff::1",
        ] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[tokio::test]
    async fn refuses_everything_else() {
        let fetcher = Fetcher::new(&["127.0.0.1:1".to_owned()]).unwrap();
        for (url, expected) in [
            ("http://127.0.0.1/", "public internet"),
            ("http://127.0.0.1:2/", "public internet"),
            // Other ways to write 127.0.0.1.
            ("http://2130706433/", "public internet"),
            ("http://0x7f.1/", "public internet"),
            ("http://0177.0.0.1/", "public internet"),
            ("http://[::1]/", "public internet"),
            ("http://[::ffff:10.0.0.1]/", "public internet"),
            ("http://169.254.169.254/latest/", "public internet"),
            // A name that leads there.
            ("http://localhost/", "public internet"),
            ("http://1.1.1.1:8080/", "usual ports"),
            ("https://example.com:22/", "usual ports"),
            ("https://a:b@example.com/", "name or password"),
            ("ftp://example.com/", "http and https"),
            // Allowed, but nothing listens there.
            ("http://127.0.0.1:1/", "cannot be reached"),
        ] {
            let error = fetcher.load(url.parse().unwrap()).await.err();
            let error = error.expect(url);
            assert!(error.contains(expected), "{url}: {error}");
        }
    }
}
