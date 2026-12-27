//! An OIDC provider. Taken from llama-lb.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};

use axum::{
    Form, Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    config::{Config, Oidc, Secret},
    db::now_ms,
};

/// Private keys as PKCS #8, and their public parts. Made for these tests.
const KEYS: [(&str, &str); 2] = [
    (
        "MC4CAQAwBQYDK2VwBCIEIFuz5KmiOqhKvQuc5Ea8XGDcT1hXpyuEIwGsHRW4yv7p",
        "urUPpmx2bbkrAgH_6UNqH2QIIiAl4SyfAhdPR6hzfV0",
    ),
    (
        "MC4CAQAwBQYDK2VwBCIEIKY98f+9gLIvyNqRlH9bh6+qCaga7fTizaOCypw6zIA7",
        "XzohKNC80KMD7lYYi5_wFmzsMbvuEiWNKor3mD_mxXg",
    ),
];

#[derive(Default)]
pub struct Inner {
    base: String,
    /// The key that signs tokens, and the ones that are published.
    pub signing_key: usize,
    pub published: Vec<usize>,
    /// Replaces claims of the next token; null removes one.
    pub claims: Value,
    /// Signs the next token with the client secret.
    pub symmetric: bool,
    /// Codes that were given out: the nonce, the PKCE challenge and the redirect URI.
    codes: HashMap<String, [String; 3]>,
    /// The last token.
    pub token: String,
}

type Shared = Arc<Mutex<Inner>>;

pub struct ProviderMock(Shared);

impl ProviderMock {
    pub async fn start() -> Self {
        let inner = Shared::default();
        let routes = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/oidc/certs", get(certs))
            .route("/oidc/token", post(token))
            .with_state(Arc::clone(&inner));
        let url = super::spawn(Router::new().nest("/auth/v1", routes)).await;
        {
            let mut inner = inner.lock().unwrap();
            // The slash at the end is part of the name.
            inner.base = format!("{url}/auth/v1/");
            inner.published = vec![0];
        }
        Self(inner)
    }

    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap()
    }

    /// Makes a server use this provider.
    pub fn configure(&self, config: &mut Config) {
        config.server.public_url = Some("https://chat.example/".into());
        config.oidc = Some(Oidc {
            issuer: self.lock().base.clone(),
            client_id: "llama-chat".into(),
            client_secret: Secret::new("client-secret"),
            name: "Log in with Rauthy".into(),
        });
    }

    /// What the login page of the provider does: the parameters of the callback.
    pub fn authorize(&self, url: &str) -> HashMap<String, String> {
        let url = url::Url::parse(url).unwrap();
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        let mut inner = self.lock();
        let endpoint = format!("{}oidc/authorize?", inner.base);
        assert!(url.as_str().starts_with(&endpoint));
        assert_eq!(query["client_id"], "llama-chat");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(query["redirect_uri"], "https://chat.example/auth/callback");
        assert!(query["scope"].split(' ').any(|scope| scope == "openid"));
        let code = format!("code-{}", inner.codes.len());
        let values = ["nonce", "code_challenge", "redirect_uri"].map(|name| query[name].clone());
        inner.codes.insert(code.clone(), values);
        HashMap::from([
            ("state".to_owned(), query["state"].clone()),
            ("code".to_owned(), code),
            ("iss".to_owned(), inner.base.clone()),
        ])
    }
}

async fn discovery(State(inner): State<Shared>) -> Json<Value> {
    let base = inner.lock().unwrap().base.clone();
    Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}oidc/authorize"),
        "token_endpoint": format!("{base}oidc/token"),
        "jwks_uri": format!("{base}oidc/certs"),
    }))
}

async fn certs(State(inner): State<Shared>) -> Json<Value> {
    let key = |i: &usize| json!({"kty": "OKP", "crv": "Ed25519", "alg": "EdDSA", "kid": format!("key-{i}"), "x": KEYS[*i].1});
    // The first is of a kind that this server does not know.
    let unknown = json!({"kty": "AKP", "alg": "ML-DSA-65", "kid": "pq", "pub": "AAAA"});
    let known = inner.lock().unwrap().published.clone();
    let keys: Vec<_> = std::iter::once(unknown)
        .chain(known.iter().map(key))
        .collect();
    Json(json!({"keys": keys}))
}

async fn token(State(inner): State<Shared>, Form(form): Form<HashMap<String, String>>) -> Response {
    let mut inner = inner.lock().unwrap();
    let Some([nonce, challenge, redirect_uri]) = inner.codes.remove(&form["code"]) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let verifier = URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
    if verifier != challenge
        || form["redirect_uri"] != redirect_uri
        || form["client_secret"] != "client-secret"
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let now = now_ms() / 1000;
    let mut claims = json!({
        "iss": inner.base, "aud": "llama-chat", "azp": "llama-chat", "sub": "sub-1",
        "nonce": nonce, "iat": now, "nbf": now, "exp": now + 300,
    });
    for (name, value) in inner.claims.take().as_object().into_iter().flatten() {
        claims[name] = value.clone();
    }
    let claims = claims.as_object_mut().unwrap();
    claims.retain(|_, value| !value.is_null());
    let (algorithm, key) = if std::mem::take(&mut inner.symmetric) {
        (
            Algorithm::HS256,
            EncodingKey::from_secret(&[1; 32]).unwrap(),
        )
    } else {
        let der = STANDARD.decode(KEYS[inner.signing_key].0).unwrap();
        (Algorithm::EdDSA, EncodingKey::from_ed_der(&der))
    };
    let mut header = Header::new(algorithm);
    header.kid = Some(format!("key-{}", inner.signing_key));
    let token = encode(&header, &claims, &key).unwrap();
    inner.token.clone_from(&token);
    drop(inner);
    Json(json!({"id_token": token, "access_token": "a", "token_type": "Bearer"})).into_response()
}
