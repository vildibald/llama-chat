use std::collections::HashMap;

use reqwest::{Client, RequestBuilder, Response, redirect::Policy};

use super::*;
use crate::{
    config::Config,
    testing::{self, LlamaLbMock, ProviderMock, TestApp},
};

struct Setup {
    llama_lb: LlamaLbMock,
    provider: ProviderMock,
    app: TestApp,
    url: String,
    http: Client,
}

/// The value of a cookie that a response sets.
fn set_cookie(response: &Response, name: &str) -> Option<String> {
    let cookies = response.headers().get_all("set-cookie");
    let mut values = cookies.iter().filter_map(|cookie| {
        let (cookie, _) = cookie.to_str().unwrap().split_once(';').unwrap();
        cookie.strip_prefix(name)?.strip_prefix('=')
    });
    values.next().map(str::to_owned)
}

fn location(response: &Response) -> &str {
    response.headers()["location"].to_str().unwrap()
}

/// The status and the code of an error.
async fn failure(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body: Value = response.json().await.unwrap();
    (status, body["error"].as_str().unwrap().to_owned())
}

impl Setup {
    async fn with(edit: impl FnOnce(&mut Config, &ProviderMock)) -> Self {
        let (llama_lb, provider) = (LlamaLbMock::start().await, ProviderMock::start().await);
        let app = testing::app(|config| {
            config.llama_lb.url = format!("{}/", llama_lb.url);
            edit(config, &provider);
        })
        .await;
        let url = testing::start(&app).await;
        let http = Client::builder().redirect(Policy::none()).build().unwrap();
        Self {
            llama_lb,
            provider,
            app,
            url,
            http,
        }
    }

    async fn passwords() -> Self {
        Self::with(|_, _| {}).await
    }

    async fn sso() -> Self {
        Self::with(|config, provider| provider.configure(config)).await
    }

    fn get(&self, path: &str, session: &str) -> RequestBuilder {
        let request = self.http.get(format!("{}{path}", self.url));
        request.header("cookie", format!("a=b; {SESSION_COOKIE}={session}"))
    }

    fn post(&self, path: &str, session: &str) -> RequestBuilder {
        let request = self.http.post(format!("{}{path}", self.url));
        request
            .header("cookie", format!("{SESSION_COOKIE}={session}"))
            .header("x-requested-with", "llama-chat")
    }

    async fn password_login(&self, password: &str) -> Response {
        let body = json!({"username": "ana", "password": password});
        let request = self.post("/auth/login", "").json(&body);
        request.send().await.unwrap()
    }

    async fn session(&self) -> String {
        let response = self.password_login("right").await;
        assert_eq!(response.status(), 204);
        set_cookie(&response, SESSION_COOKIE).unwrap()
    }

    async fn status(&self, path: &str, session: &str) -> u16 {
        let response = self.get(path, session).send().await.unwrap();
        response.status().as_u16()
    }

    /// The only model, whose name tells the API key.
    async fn model(&self, session: &str) -> String {
        let response = self.get("/api/models", session).send().await.unwrap();
        assert_eq!(response.status(), 200);
        let body: Value = response.json().await.unwrap();
        body["data"][0]["id"].as_str().unwrap().to_owned()
    }

    /// Goes to the provider and logs in there. Returns the cookie and the parameters to come back
    /// with.
    async fn begin(&self) -> (String, HashMap<String, String>) {
        let response = self.get("/auth/oidc/login", "").send().await.unwrap();
        assert_eq!(response.status(), 303);
        let pending = set_cookie(&response, PENDING_COOKIE).unwrap();
        (pending, self.provider.authorize(location(&response)))
    }

    /// The session, or the code of an error.
    async fn end(
        &self,
        pending: &str,
        parameters: &HashMap<String, String>,
    ) -> Result<String, String> {
        let mut url = url::Url::parse(&format!("{}/auth/callback", self.url)).unwrap();
        url.query_pairs_mut().extend_pairs(parameters);
        let request = self.http.get(url);
        let request = request.header("cookie", format!("{PENDING_COOKIE}={pending}"));
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 303);
        assert_eq!(set_cookie(&response, PENDING_COOKIE).unwrap(), "");
        let session = set_cookie(&response, SESSION_COOKIE);
        if let Some(code) = location(&response).strip_prefix("/?login_error=") {
            assert_eq!(session, None);
            return Err(code.to_owned());
        }
        assert_eq!(location(&response), "/");
        Ok(session.unwrap())
    }

    async fn sso_login(&self) -> Result<String, String> {
        let (pending, parameters) = self.begin().await;
        self.end(&pending, &parameters).await
    }
}

fn error(code: &str) -> Result<String, String> {
    Err(code.to_owned())
}

#[tokio::test]
async fn a_session_lasts_from_login_to_logout() {
    let setup = Setup::passwords().await;
    let options = setup.get("/auth/options", "").send().await.unwrap();
    assert_eq!(options.json::<Value>().await.unwrap(), json!({"sso": null}));

    let response = setup.password_login("right").await;
    let cookie = response.headers()["set-cookie"].to_str().unwrap();
    for attribute in [
        "Path=/;",
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Max-Age=43200",
    ] {
        assert!(cookie.contains(attribute), "{cookie}");
    }
    assert_eq!(response.headers()["cache-control"], "no-store");
    let session = set_cookie(&response, SESSION_COOKIE).unwrap();
    let me = setup.get("/auth/me", &session).send().await.unwrap();
    assert_eq!(
        me.json::<Value>().await.unwrap(),
        json!({"username": "ana", "admin": false, "memory": true})
    );

    let other = setup.session().await;
    let logout = setup.post("/auth/logout", &session).send().await.unwrap();
    assert_eq!(logout.status(), 204);
    assert_eq!(set_cookie(&logout, SESSION_COOKIE).unwrap(), "");
    assert_eq!(setup.status("/auth/me", &session).await, 401);
    assert_eq!(setup.status("/auth/me", &other).await, 200);
}

#[tokio::test]
async fn the_role_comes_with_every_login() {
    let setup = Setup::passwords().await;
    let is_admin = async |session: &str| {
        let me = setup.get("/auth/me", session).send().await.unwrap();
        me.json::<Value>().await.unwrap()["admin"] == true
    };
    let first = setup.session().await;
    assert!(!is_admin(&first).await);
    setup.llama_lb.lock().role = "admin";
    assert!(!is_admin(&first).await);
    let second = setup.session().await;
    assert!(is_admin(&second).await);
    setup.llama_lb.lock().role = "standard";
    setup.session().await;
    assert!(!is_admin(&second).await, "in all sessions");
}

#[tokio::test]
async fn nothing_works_without_a_session() {
    let setup = Setup::passwords().await;
    for path in ["/auth/me", "/api/models"] {
        for session in ["", "junk"] {
            let response = setup.get(path, session).send().await.unwrap();
            let expected = (401, "not-logged-in".to_owned());
            assert_eq!(failure(response).await, expected, "{path}");
        }
    }
    let user = setup.app.app.db.ensure_user(7, "ana").await.unwrap();
    let db = &setup.app.app.db;
    db.add_session("expired", user, now_ms() - 1).await.unwrap();
    assert_eq!(setup.status("/auth/me", "expired").await, 401);
}

#[tokio::test]
async fn other_sites_cannot_make_changes() {
    let setup = Setup::passwords().await;
    let session = setup.session().await;
    // Every route that changes something. Add new ones here.
    for route in [
        "POST /auth/logout",
        "POST /auth/login",
        "POST /api/conversations",
        "PATCH /api/conversations/x",
        "DELETE /api/conversations/x",
        "POST /api/conversations/x/messages",
        "DELETE /api/videos/x",
        "POST /api/announcements/1/close",
        "POST /api/conversations/x/approvals/x",
        "POST /api/conversations/x/searches/x",
        "POST /api/computers/codes",
        "POST /api/computers/pair",
        "PUT /api/computers/yolo",
        "DELETE /api/computers/1",
        "DELETE /api/computers/1/allowed",
        "POST /api/admin/announcements",
        "PUT /api/admin/announcements/1",
        "DELETE /api/admin/announcements/1",
        "PUT /api/admin/preferred-models",
        "PUT /api/memory",
        "POST /api/memory/notes",
        "DELETE /api/memory/notes",
        "PUT /api/memory/notes/1",
        "DELETE /api/memory/notes/1",
    ] {
        let (method, path) = route.split_once(' ').unwrap();
        let method = method.parse().unwrap();
        let request = setup.http.request(method, format!("{}{path}", setup.url));
        let request = request.header("cookie", format!("{SESSION_COOKIE}={session}"));
        let response = request.send().await.unwrap();
        let expected = (403, "missing-header".to_owned());
        assert_eq!(failure(response).await, expected, "{route}");
    }
    assert_eq!(setup.status("/auth/me", &session).await, 200);
}

#[tokio::test]
async fn says_why_a_password_is_refused() {
    let setup = Setup::passwords().await;
    // Also the name of an API key with the key itself, which llama-lb does not refuse.
    for password in ["wrong", "key"] {
        let response = setup.password_login(password).await;
        assert_eq!(set_cookie(&response, SESSION_COOKIE), None);
        let expected = (401, "wrong-password".to_owned());
        assert_eq!(failure(response).await, expected);
    }
    for (broken, status, code) in [
        (StatusCode::TOO_MANY_REQUESTS, 429, "too-many-attempts"),
        (StatusCode::INTERNAL_SERVER_ERROR, 502, "unavailable"),
    ] {
        setup.llama_lb.lock().broken = Some(broken);
        let response = setup.password_login("right").await;
        assert_eq!(failure(response).await, (status, code.to_owned()));
    }
    let setup = Setup::with(|config, _| config.llama_lb.url = "http://127.0.0.1:1".into()).await;
    let response = setup.password_login("right").await;
    assert_eq!(failure(response).await, (502, "unavailable".to_owned()));
}

#[tokio::test]
async fn llama_lb_learns_the_address_of_the_client() {
    let setup = Setup::passwords().await;
    setup.password_login("wrong").await;
    assert_eq!(setup.llama_lb.lock().forwarded_for, "127.0.0.1");
    let body = json!({"username": "ana", "password": "wrong"});
    let request = setup.post("/auth/login", "").json(&body);
    let request = request.header("x-forwarded-for", "6.6.6.6, 1.1.1.1");
    request.send().await.unwrap();
    assert_eq!(
        setup.llama_lb.lock().forwarded_for,
        "6.6.6.6, 1.1.1.1, 127.0.0.1"
    );
}

#[tokio::test]
async fn a_user_gets_one_key_that_is_stored_encrypted() {
    let setup = Setup::passwords().await;
    let first = setup.session().await;
    assert_eq!(setup.model(&first).await, "model-of-k1");
    let second = setup.session().await;
    assert_eq!(setup.model(&second).await, "model-of-k1");
    assert_eq!(setup.llama_lb.lock().made, 1);

    let user = setup.app.app.db.session_user(&first).await.unwrap();
    let user = user.unwrap();
    assert_eq!(user.key_id.as_deref(), Some("k1"));
    let sealed = user.key_ciphertext.unwrap();
    assert!(!sealed.windows(7).any(|part| part == b"sk-llb-"));
}

#[tokio::test]
async fn many_logins_at_once_make_one_key() {
    let setup = Setup::passwords().await;
    let logins = [(); 4].map(|()| setup.password_login("right"));
    let [a, b, c, d] = logins;
    let responses: [Response; 4] = tokio::join!(a, b, c, d).into();
    assert!(responses.iter().all(|response| response.status() == 204));
    assert_eq!(setup.llama_lb.lock().made, 1);
}

#[tokio::test]
async fn a_lost_or_expired_key_is_replaced() {
    let setup = Setup::passwords().await;
    setup.session().await;
    setup.llama_lb.lock().keys.clear();
    assert_eq!(setup.model(&setup.session().await).await, "model-of-k2");
    setup.llama_lb.lock().keys[0]["expires_at"] = json!(now_ms() - 1);
    assert_eq!(setup.model(&setup.session().await).await, "model-of-k3");
    assert_eq!(setup.llama_lb.lock().keys.len(), 1, "the old one is gone");
}

#[tokio::test]
async fn a_key_of_another_secret_is_replaced() {
    let setup = Setup::passwords().await;
    let session = setup.session().await;
    let app = &setup.app.app;
    let user = app.db.session_user(&session).await.unwrap().unwrap();
    let other = crate::crypto::Keys::derive(&testing::secret(2)).unwrap();
    let sealed = other.encrypt("users/1", &Secret::new("x")).unwrap();
    app.db.set_key(user.id, "k1", &sealed).await.unwrap();

    let response = setup.get("/api/models", &session).send().await.unwrap();
    assert_eq!(failure(response).await, (401, "not-logged-in".to_owned()));
    assert_eq!(setup.model(&setup.session().await).await, "model-of-k2");
    assert_eq!(setup.llama_lb.lock().keys.len(), 1);
}

#[tokio::test]
async fn a_key_that_was_disabled_ends_the_sessions_and_is_not_replaced() {
    let setup = Setup::passwords().await;
    let (session, other) = (setup.session().await, setup.session().await);
    setup.llama_lb.lock().keys[0]["enabled"] = json!(false);
    let response = setup.get("/api/models", &session).send().await.unwrap();
    assert_eq!(set_cookie(&response, SESSION_COOKIE).unwrap(), "");
    assert_eq!(failure(response).await, (401, "not-logged-in".to_owned()));
    assert_eq!(setup.status("/auth/me", &other).await, 401);

    let response = setup.password_login("right").await;
    assert_eq!(failure(response).await, (403, "key-disabled".to_owned()));
    assert_eq!(setup.llama_lb.lock().made, 1);
    setup.llama_lb.lock().keys[0]["enabled"] = json!(true);
    assert_eq!(setup.model(&setup.session().await).await, "model-of-k1");
}

#[tokio::test]
async fn an_outage_of_llama_lb_does_not_end_the_session() {
    let setup = Setup::passwords().await;
    let session = setup.session().await;
    setup.llama_lb.lock().broken = Some(StatusCode::INTERNAL_SERVER_ERROR);
    let response = setup.get("/api/models", &session).send().await.unwrap();
    assert_eq!(failure(response).await, (502, "unavailable".to_owned()));
    setup.llama_lb.lock().broken = None;
    setup.model(&session).await;
}

#[tokio::test]
async fn users_have_keys_of_their_own() {
    let setup = Setup::passwords().await;
    let ana = setup.session().await;
    setup.llama_lb.lock().id = 8;
    // Someone else, who has the name of the first by now.
    let other = setup.session().await;
    assert_eq!(setup.model(&ana).await, "model-of-k1");
    assert_eq!(setup.model(&other).await, "model-of-k2");
}

#[tokio::test]
async fn single_sign_on_is_exchanged_for_a_session() {
    let setup = Setup::sso().await;
    let options = setup.get("/auth/options", "").send().await.unwrap();
    assert_eq!(
        options.json::<Value>().await.unwrap(),
        json!({"sso": "Log in with Rauthy"})
    );
    let session = setup.sso_login().await.unwrap();
    assert_eq!(setup.model(&session).await, "model-of-k1");
    let sent = setup.llama_lb.lock().id_tokens.clone();
    assert_eq!(sent, [setup.provider.lock().token.clone()]);
    let session = setup.sso_login().await.unwrap();
    assert_eq!(setup.model(&session).await, "model-of-k1");

    assert_eq!(setup.password_login("right").await.status(), 404);
}

#[tokio::test]
async fn without_a_provider_there_is_no_single_sign_on() {
    let setup = Setup::passwords().await;
    assert_eq!(setup.status("/auth/oidc/login", "").await, 404);
    assert_eq!(setup.status("/auth/callback", "").await, 404);
}

#[tokio::test]
async fn says_why_single_sign_on_is_refused() {
    let setup = Setup::sso().await;
    for code in ["no-role", "name-taken", "bad-name", "disabled"] {
        setup.llama_lb.lock().refusal = Some(code);
        assert_eq!(setup.sso_login().await, error(code));
    }
    setup.llama_lb.lock().refusal = Some("new-code");
    assert_eq!(setup.sso_login().await, error("unavailable"));
    // llama-lb does not know this client, does not take the token, or cannot reach the provider.
    for status in [
        StatusCode::NOT_FOUND,
        StatusCode::UNAUTHORIZED,
        StatusCode::BAD_GATEWAY,
    ] {
        setup.llama_lb.lock().broken = Some(status);
        assert_eq!(setup.sso_login().await, error("unavailable"));
    }
}

#[tokio::test]
async fn refuses_wrong_id_tokens() {
    let setup = Setup::sso().await;
    let now = now_ms() / 1000;
    for claims in [
        json!({"iss": "https://evil.example/"}),
        json!({"aud": "llama-lb"}),
        json!({"aud": ["llama-chat", "llama-lb"], "azp": "llama-lb"}),
        json!({"exp": now - 120}),
        json!({"exp": null}),
        json!({"nbf": now + 600}),
        json!({"nonce": "another"}),
        json!({"nonce": null}),
        json!({"sub": null}),
    ] {
        setup.provider.lock().claims = claims.clone();
        assert_eq!(setup.sso_login().await, error("failed"), "{claims}");
    }
    setup.provider.lock().symmetric = true;
    assert_eq!(setup.sso_login().await, error("failed"));
    assert_eq!(setup.llama_lb.lock().id_tokens, Vec::<String>::new());
    setup.sso_login().await.unwrap();
}

#[tokio::test]
async fn refuses_answers_that_do_not_belong_to_the_login() {
    let setup = Setup::sso().await;
    let (pending, good) = setup.begin().await;
    let (other, _) = setup.begin().await;
    for (name, value) in [
        ("state", "another"),
        ("iss", "https://evil.example/"),
        ("error", "access_denied"),
        ("code", "made-up"),
    ] {
        let mut parameters = good.clone();
        parameters.insert(name.to_owned(), value.to_owned());
        let end = setup.end(&pending, &parameters).await;
        assert_eq!(end, error("failed"), "{name}");
    }
    assert_eq!(setup.end(&other, &good).await, error("failed"));
    for pending in ["", "junk", &pending[1..]] {
        assert_eq!(setup.end(pending, &good).await, error("expired"));
    }
    setup.end(&pending, &good).await.unwrap();
    let again = setup.end(&pending, &good).await;
    assert_eq!(again, error("failed"), "a code works once");
}

#[tokio::test]
async fn follows_new_keys_of_the_provider() {
    let setup = Setup::sso().await;
    setup.sso_login().await.unwrap();
    {
        let mut provider = setup.provider.lock();
        provider.signing_key = 1;
        provider.published = vec![0, 1];
    }
    assert_eq!(setup.sso_login().await, error("failed"), "not asked again");
    setup.app.app.oidc.as_ref().unwrap().age_keys().await;
    setup.sso_login().await.unwrap();
}

#[tokio::test]
async fn a_provider_that_is_down_is_reported() {
    let setup = Setup::with(|config, provider| {
        provider.configure(config);
        config.oidc.as_mut().unwrap().issuer = "http://127.0.0.1:1".into();
    })
    .await;
    let response = setup.get("/auth/oidc/login", "").send().await.unwrap();
    assert_eq!(location(&response), "/?login_error=unavailable");
}

#[tokio::test]
async fn the_browser_never_sees_a_key_or_a_token() {
    let setup = Setup::sso().await;
    let (pending, parameters) = setup.begin().await;
    let callback =
        url::Url::parse_with_params(&format!("{}/auth/callback", setup.url), &parameters);
    let request = setup.http.get(callback.unwrap());
    let request = request.header("cookie", format!("{PENDING_COOKIE}={pending}"));
    let mut responses = vec![request.send().await.unwrap()];
    let session = set_cookie(&responses[0], SESSION_COOKIE).unwrap();
    for path in ["/auth/options", "/auth/me", "/api/models"] {
        responses.push(setup.get(path, &session).send().await.unwrap());
    }
    let logout = setup.post("/auth/logout", &session);
    responses.push(logout.send().await.unwrap());

    let id_token = setup.provider.lock().token.clone();
    for response in responses {
        let path = response.url().path().to_owned();
        assert!(response.status().as_u16() < 400, "{path}");
        let head = format!("{:?}", response.headers());
        let text = head + &response.text().await.unwrap();
        for secret in [
            testing::KEY,
            testing::TOKEN,
            id_token.as_str(),
            "client-secret",
        ] {
            assert!(!text.contains(secret), "{path}: {text}");
        }
    }
}

/// Logs in with a browser for the desktop app. Returns where the browser goes in the end.
async fn login_for_app(setup: &Setup, verifier: &str) -> String {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
    let path = format!("/auth/oidc/login?challenge={challenge}&port=4321");
    let response = setup.get(&path, "").send().await.unwrap();
    assert_eq!(response.status(), 303);
    let pending = set_cookie(&response, PENDING_COOKIE).unwrap();
    let parameters = setup.provider.authorize(location(&response));
    let mut url = url::Url::parse(&format!("{}/auth/callback", setup.url)).unwrap();
    url.query_pairs_mut().extend_pairs(&parameters);
    let request = setup.http.get(url);
    let request = request.header("cookie", format!("{PENDING_COOKIE}={pending}"));
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), 303);
    assert_eq!(set_cookie(&response, SESSION_COOKIE), None);
    location(&response).to_owned()
}

async fn fetch(setup: &Setup, code: &str, verifier: &str) -> Response {
    let body = json!({"code": code, "verifier": verifier});
    let request = setup.post("/auth/app", "").json(&body);
    request.send().await.unwrap()
}

#[tokio::test]
async fn a_browser_logs_in_for_the_desktop_app() {
    let setup = Setup::sso().await;
    let verifier = random_id();
    let to = login_for_app(&setup, &verifier).await;
    let code = to.strip_prefix("http://127.0.0.1:4321/?code=").unwrap();
    let response = fetch(&setup, code, &verifier).await;
    assert_eq!(response.status(), 204);
    let session = set_cookie(&response, SESSION_COOKIE).unwrap();
    assert_eq!(setup.model(&session).await, "model-of-k1");
    let again = failure(fetch(&setup, code, &verifier).await).await;
    assert_eq!(again, (401, "expired".to_owned()));
}

#[tokio::test]
async fn only_the_app_that_began_gets_the_login() {
    let setup = Setup::sso().await;
    let verifier = random_id();
    let to = login_for_app(&setup, &verifier).await;
    let code = to.rsplit_once('=').unwrap().1;
    for verifier in [random_id(), verifier] {
        let response = fetch(&setup, code, &verifier).await;
        assert_eq!(set_cookie(&response, SESSION_COOKIE), None);
        assert_eq!(failure(response).await, (401, "expired".to_owned()));
    }
    let logins = AppLogins::default();
    let code = logins.add("c".to_owned(), "s".to_owned());
    for login in logins.0.lock().unwrap().values_mut() {
        login.expires_at = now_ms();
    }
    assert_eq!(logins.take(&code, "v"), None);
}

#[tokio::test]
async fn the_desktop_app_learns_why_a_login_failed() {
    let setup = Setup::sso().await;
    setup.llama_lb.lock().refusal = Some("no-role");
    let to = login_for_app(&setup, &random_id()).await;
    assert_eq!(to, "http://127.0.0.1:4321/?error=no-role");
}

#[tokio::test]
async fn refuses_a_wrong_address_of_the_desktop_app() {
    let setup = Setup::sso().await;
    let good = "a".repeat(43);
    for query in [
        format!("challenge={good}"),
        "port=4321".to_owned(),
        format!("challenge={good}&port=80"),
        format!("challenge={good}&port=4321@evil.example"),
        format!("challenge={good}x&port=4321"),
        format!("challenge={}%2F&port=4321", &good[1..]),
    ] {
        let path = format!("/auth/oidc/login?{query}");
        assert_eq!(setup.status(&path, "").await, 400, "{query}");
    }
}
