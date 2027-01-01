use axum::{
    extract::State,
    http::{HeaderMap, Uri},
    response::{IntoResponse as _, Redirect},
};

use super::*;

const TOOLS: [&str; 2] = ["web__search", "web__read"];

/// `SearXNG`, Exa and a site in one.
#[derive(Clone, Default)]
struct Net(Arc<Mutex<Received>>);

#[derive(Default)]
struct Received {
    /// The answer of `SearXNG`. Without one, it is broken.
    searxng: Option<Value>,
    exa: Option<(u16, Value)>,
    /// The path and body of each request.
    asked: Vec<(String, String)>,
    key: String,
}

impl Net {
    fn asked(&self) -> Vec<(String, String)> {
        std::mem::take(&mut self.0.lock().unwrap().asked)
    }
}

async fn answer(
    State(net): State<Net>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> axum::response::Response {
    let path = uri.to_string();
    let (searxng, exa) = {
        let mut net = net.0.lock().unwrap();
        net.asked.push((path.clone(), body));
        if let Some(key) = headers.get("x-api-key") {
            key.to_str().unwrap().clone_into(&mut net.key);
        }
        (net.searxng.clone(), net.exa.clone())
    };
    let html = |text: &str| ([("content-type", "text/html")], text.to_owned()).into_response();
    let typed = |mime: &'static str, body: Vec<u8>| ([("content-type", mime)], body);
    match path.as_str() {
        "/searxng/search" => searxng.map_or_else(
            || StatusCode::BAD_GATEWAY.into_response(),
            |answer| Json(answer).into_response(),
        ),
        "/exa/search" => {
            let (status, answer) = exa.unwrap();
            (StatusCode::from_u16(status).unwrap(), Json(answer)).into_response()
        }
        "/page" => html(
            "<title>Hoses</title><p>Garden hoses <a href='/more?x=1'>more</a> \
             <a href='/moved'>moved</a>, <a href=/inside>inside</a> <a href=/loop>loop</a> \
             <a href=/long>long</a> <a href=/deep>deep</a> <a href=/empty>empty</a> \
             <a href=/large>large</a> <a href=/gone>gone</a> <a href=/picture>picture</a> \
             <a href=/zip>zip</a> <a href=/data>data</a> <a href=/old>old</a> <a href=/pdf>pdf</a>",
        ),
        "/more?x=1" => html("<p>More about hoses"),
        "/moved" => Redirect::to("/more?x=1").into_response(),
        // Not one of the allowed hosts.
        "/inside" => Redirect::to("http://127.0.0.1:1/").into_response(),
        "/loop" => Redirect::to("/loop").into_response(),
        "/long" => html(&format!("<p>{}end", "é".repeat(20_000))),
        "/deep" => html(&("<b><i>".repeat(100_000) + &"<p>x".repeat(1000))),
        "/empty" => html("<script>app()</script>"),
        "/large" => html(&"x".repeat(6 << 20)),
        "/picture" => typed("image/png", vec![1]).into_response(),
        "/zip" => typed("application/zip", vec![0, 1]).into_response(),
        "/data" => typed("application/json", b"{\"a\": 1}".into()).into_response(),
        "/old" => typed("text/html; charset=windows-1250", b"<p>\xbeah".into()).into_response(),
        "/pdf" => typed("application/pdf", b"%PDF-1.7".into()).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

struct Web {
    setup: Setup,
    net: Net,
    url: String,
}

impl std::ops::Deref for Web {
    type Target = Setup;

    fn deref(&self) -> &Setup {
        &self.setup
    }
}

impl Web {
    async fn new(format: Format, edit: impl FnOnce(&mut crate::config::Web, &str)) -> Self {
        let net = Net::default();
        let app = Router::new().fallback(answer).with_state(net.clone());
        let url = testing::spawn(app).await;
        let setup = Setup::with(format, NONE, |config| {
            config.web.private_hosts = vec![url.trim_start_matches("http://").to_owned()];
            edit(&mut config.web, &url);
        });
        let setup = setup.await;
        Self { setup, net, url }
    }

    async fn with_searxng(format: Format) -> Self {
        Self::new(format, |web, url| {
            web.searxng_url = format!("{url}/searxng");
        })
        .await
    }

    fn finds(&self, results: &Value) {
        let answer = json!({"results": results, "unresponsive_engines": []});
        self.net.0.lock().unwrap().searxng = Some(answer);
    }

    /// Lets the model call a tool after the message, and returns the result as the page gets it.
    async fn use_tool(&self, text: &str, tool: &str, arguments: Value) -> Value {
        let format = Format::Responses;
        self.reply(called(format, &[(tool, &arguments.to_string())]));
        self.reply(said(format, "Good."));
        let events = self.say(text).await;
        let result = events.into_iter().find(|(name, _)| name == "tool_result");
        result.expect("the tool did not run").1
    }

    async fn read(&self, path: &str) -> (String, bool) {
        let url = format!("{}{path}", self.url);
        let result = self.use_tool("Go", TOOLS[1], json!({"url": url})).await;
        let text = result["output"].as_str().unwrap().to_owned();
        (text, result["is_error"] == true)
    }
}

#[tokio::test]
async fn searches_and_reads() {
    for format in FORMATS {
        let web = Web::with_searxng(format).await;
        let page = format!("{}/page", web.url);
        web.finds(&json!([
            {"title": " Hoses\n", "url": page, "content": "All  about hoses",
             "publishedDate": "2026-12-30T10:00:00"},
            {"title": "Bad", "url": "javascript:alert(1)", "content": ""},
            {"title": "", "url": "https://b.example/", "content": null, "publishedDate": null},
        ]));
        let search = json!({"words": "garden  hose & more", "time": "month"}).to_string();
        let read = json!({"url": page}).to_string();
        web.reply(called(format, &[(TOOLS[0], &search)]));
        web.reply(called(format, &[(TOOLS[1], &read)]));
        web.reply(said(format, "Hoses are long."));
        let events = web.say("How long are hoses?").await;
        let results: Vec<_> = events
            .iter()
            .filter(|(name, _)| name == "tool_result")
            .collect();
        let (found, page_read) = (&results[0].1, &results[1].1);
        let today = web.app.app.db.today().await.unwrap();
        let text = found["output"].as_str().unwrap();
        assert!(text.starts_with(&format!("Today is {today}. This is from the web.")));
        assert!(
            text.ends_with(&format!(
                "\n\nHoses\n{page}\nFrom 2026-12-30\nAll about hoses\n\nhttps://b.example/\n\
             https://b.example/"
            )),
            "{text}"
        );
        assert_eq!(
            found["sources"],
            json!([
                {"title": "Hoses", "url": page},
                {"title": "https://b.example/", "url": "https://b.example/"},
            ])
        );
        let text = page_read["output"].as_str().unwrap();
        assert!(
            text.starts_with(&format!("Hoses\n{page}\nThis is from the web.")),
            "{text}"
        );
        assert!(text.contains(&format!("Garden hoses [more]({}/more?x=1)", web.url)));
        assert!(text.ends_with("This is the end.]"));
        assert_eq!(
            page_read["sources"],
            json!([{"title": "Hoses", "url": page}])
        );
        assert_eq!(
            web.net.asked()[0],
            (
                "/searxng/search".to_owned(),
                "q=garden+hose+%26+more&format=json&time_range=month".to_owned(),
            )
        );
        // Stored for the page, and not for the model.
        let stored = json!(web.items().await).to_string();
        assert_eq!(stored.matches("\"sources\"").count(), 2);
        assert!(!web.asked(2).to_string().contains("\"sources\""));
        assert_eq!(web.offered(0), TOOLS);
    }
}

#[tokio::test]
async fn reads_only_known_addresses() {
    let web = Web::with_searxng(Format::Responses).await;
    let page = format!("{}/page", web.url);
    // The model has it from nowhere. Its own calls and the refusals do not count.
    for _ in 0..2 {
        let result = web.use_tool("Go", TOOLS[1], json!({"url": page})).await;
        assert_eq!(result["is_error"], true);
        let text = result["output"].as_str().unwrap();
        assert!(text.contains("not in the conversation") && !text.contains(&page));
    }
    assert_eq!(web.net.asked(), []);
    let result = web
        .use_tool(&format!("Read {page}."), TOOLS[1], json!({"url": page}))
        .await;
    assert_eq!(result["is_error"], false);
    // A link of the page, and one with something added.
    assert!(!web.read("/more?x=1").await.1);
    assert!(web.read("/more?x=1&secret=2").await.1);
    let asked: Vec<_> = web.net.asked().into_iter().map(|(path, _)| path).collect();
    assert_eq!(asked, ["/page", "/more?x=1"]);
}

#[tokio::test]
async fn says_why_a_page_cannot_be_read() {
    let web = Web::with_searxng(Format::Responses).await;
    web.say_page().await;
    for (path, expected) in [
        ("/gone", "status 404"),
        ("/inside", "public internet"),
        ("/loop", "without an end"),
        ("/deep", "too complicated"),
        ("/empty", "JavaScript"),
        ("/large", "At most 5 MB"),
        ("/picture", "image/png"),
        ("/zip", "application/zip"),
        ("/pdf", "This server cannot read this type of file."),
    ] {
        let (text, is_error) = web.read(path).await;
        assert!(is_error && text.contains(expected), "{path}: {text}");
    }
    for (path, expected) in [
        ("/moved", "/more?x=1\nThis is from the web."),
        ("/data", "\n\n{\"a\": 1}\n\n"),
        ("/old", "\n\nľah\n\n"),
    ] {
        let (text, is_error) = web.read(path).await;
        assert!(!is_error && text.contains(expected), "{path}: {text}");
    }
}

impl Web {
    async fn say_page(&self) {
        let page = format!("{}/page", self.url);
        let result = self.use_tool(&page, TOOLS[1], json!({"url": page})).await;
        assert_eq!(result["is_error"], false, "{result}");
    }
}

#[tokio::test]
async fn reads_on_without_asking_the_site_again() {
    let web = Web::with_searxng(Format::Responses).await;
    web.say_page().await;
    let (text, _) = web.read("/long").await;
    assert!(text.ends_with("[Characters 0 to 20000 of 20003. Read on with start 20000.]"));
    let url = format!("{}/long", web.url);
    let read = async |start: Value| {
        let arguments = json!({"url": url, "start": start});
        let result = web.use_tool("Go", TOOLS[1], arguments).await;
        result["output"].as_str().unwrap().to_owned()
    };
    let text = read(json!("20000")).await;
    assert!(text.ends_with("\n\nend\n\n[Characters 20000 to 20003 of 20003. This is the end.]"));
    assert_eq!(
        read(json!(20003)).await,
        "The page ends after 20003 characters."
    );
    assert_eq!(web.net.asked().len(), 2);
}

#[tokio::test]
async fn exa_steps_in() {
    let web = Web::new(Format::Responses, |web, url| {
        web.searxng_url = format!("{url}/searxng/");
        web.exa_api_key = Some(Secret::new("key"));
        web.exa_url = format!("{url}/exa/");
    });
    let web = web.await;
    let exa = |status: u16, answer: Value| {
        web.net.0.lock().unwrap().exa = Some((status, answer));
    };
    let found = json!({"results": [{
        "title": "Hoses", "url": "https://a.example/", "publishedDate": "2026-12-30T10:00:00.000Z",
        "highlights": ["One\ntwo", "three"],
    }]});
    exa(200, found);
    let search = json!({"words": "hose", "time": "year"});
    let expected = "Hoses\nhttps://a.example/\nFrom 2026-12-30\nOne two … three";
    let poor = json!({"title": "a", "url": "https://b.example/", "engines": ["mojeek"]});
    let poor = json!({"results": [poor], "unresponsive_engines": [["google", "CAPTCHA"]]});
    // It is broken, its engines fail, it finds nothing, and only one engine is left.
    for searxng in [
        None,
        Some(json!({"results": [], "unresponsive_engines": [["google", "CAPTCHA"]]})),
        Some(json!({"results": [], "unresponsive_engines": []})),
        Some(poor.clone()),
    ] {
        web.net.0.lock().unwrap().searxng = searxng;
        let result = web.use_tool("Go", TOOLS[0], search.clone()).await;
        assert!(
            result["output"].as_str().unwrap().ends_with(expected),
            "{result}"
        );
        let asked = web.net.asked();
        assert_eq!((asked.len(), asked[1].0.as_str()), (2, "/exa/search"));
        let body: Value = serde_json::from_str(&asked[1].1).unwrap();
        let since = web.app.app.db.day_ago(366).await.unwrap();
        assert_eq!(
            body,
            json!({
                "query": "hose", "type": "auto", "numResults": 8, "contents": {"highlights": true},
                "startPublishedDate": format!("{since}T00:00:00.000Z"),
            })
        );
    }
    assert_eq!(web.net.0.lock().unwrap().key, "key");
    // Poor results are better than none, also when the free credits are used up.
    exa(200, json!({"results": []}));
    for _ in 0..2 {
        let result = web.use_tool("Go", TOOLS[0], search.clone()).await;
        assert_eq!(result["sources"][0]["url"], "https://b.example/");
        exa(402, json!({"error": "no credits"}));
    }
    // SearXNG has found nothing, which is an answer.
    let nothing = json!({"results": [], "unresponsive_engines": []});
    web.net.0.lock().unwrap().searxng = Some(nothing);
    let result = web.use_tool("Go", TOOLS[0], search.clone()).await;
    assert!(
        result["output"]
            .as_str()
            .unwrap()
            .contains("Nothing found.")
    );
    web.net.0.lock().unwrap().searxng = None;
    let result = web.use_tool("Go", TOOLS[0], search.clone()).await;
    assert_eq!(result["is_error"], true);
    assert!(
        result["output"]
            .as_str()
            .unwrap()
            .contains("does not work at the moment")
    );
    // As long as SearXNG finds something, Exa is not asked.
    web.net.asked();
    web.finds(&json!([{"title": "a", "url": "https://a.example/", "content": "b"}]));
    web.use_tool("Go", TOOLS[0], search).await;
    assert_eq!(web.net.asked().len(), 1);
}

#[tokio::test]
async fn the_page_asks_exa() {
    let web = Web::new(Format::Responses, |web, url| {
        web.exa_in_browser = true;
        web.searxng_url = format!("{url}/searxng");
    });
    let web = web.await;
    web.finds(&json!([{"title": "Reserve", "url": "https://reserve.example/", "content": ""}]));
    let found = |results: Value| {
        let text = json!({"results": results}).to_string();
        let result = json!({"result": {"content": [{"type": "text", "text": text}]}});
        format!("event: message\ndata: {result}\n\n")
    };
    let hit = json!([{
        "title": "Hoses", "url": "https://a.example/", "publishedDate": "2026-12-30T10:00:00.000Z",
        "highlights": ["One\ntwo", "three"],
    }]);
    let refused = json!({"result": {"isError": true, "content": [{"text": "no"}]}}).to_string();
    let good = "https://a.example/";
    let reserve = "https://reserve.example/";
    for (status, text, expected) in [
        (200, found(hit.clone()), good),
        // Without an event around it.
        (
            200,
            found(hit)["event: message\ndata: ".len()..].to_owned(),
            good,
        ),
        (200, found(json!([])), reserve),
        (200, refused, reserve),
        (200, "junk".to_owned(), reserve),
        (429, String::new(), reserve),
        (0, String::new(), reserve),
    ] {
        let search = json!({"words": "hose", "time": "day"}).to_string();
        web.reply(called(Format::Responses, &[(TOOLS[0], &search)]));
        web.reply(said(Format::Responses, "Good."));
        let mut answer = Answer::new(web.post("ana", &json!({"text": "Go"})).await);
        let asked = answer.next("search").await;
        let since = web.app.app.db.day_ago(1).await.unwrap();
        assert_eq!(
            asked["url"],
            "https://mcp.exa.ai/mcp?tools=web_search_advanced_exa"
        );
        assert_eq!(
            asked["body"]["params"]["arguments"],
            json!({
                "query": "hose", "type": "auto", "numResults": 8, "enableHighlights": true,
                "startPublishedDate": since,
            })
        );
        let path = format!(
            "/api/conversations/{}/searches/{}",
            web.chat,
            asked["id"].as_str().unwrap()
        );
        let send = async |who: &str, path: &str, body: Value| {
            let request = web.http.post(format!("{}{path}", web.setup.url));
            let request = request
                .header("cookie", format!("llama_chat_session={who}"))
                .header("x-requested-with", "llama-chat");
            request.json(&body).send().await.unwrap().status().as_u16()
        };
        let body = json!({"status": status, "text": text});
        // Nobody else can answer, and nobody twice.
        assert_eq!(send("ben", &path, body.clone()).await, 404);
        let other = path.replace(&web.chat, "x");
        assert_eq!(send("ana", &other, body.clone()).await, 404);
        assert_eq!(send("ana", &path, json!({"status": "a"})).await, 400);
        assert_eq!(send("ana", &path, body.clone()).await, 204);
        assert_eq!(send("ana", &path, body).await, 404);
        let result = answer.next("tool_result").await;
        assert_eq!(result["sources"][0]["url"], expected, "{status} {text}");
        assert_eq!(web.net.asked().len(), usize::from(expected == reserve));
        answer.next("done").await;
    }
}

#[tokio::test]
async fn is_there_only_if_it_is_on() {
    let format = Format::Responses;
    let exa_only = Web::new(format, |web, _| web.exa_api_key = Some(Secret::new("key")));
    let web = exa_only.await;
    web.reply(said(format, "Hi."));
    web.say("Hello").await;
    assert_eq!(web.offered(0), TOOLS);
    let off = vec!["web".to_owned()];
    web.change(Change {
        tools_off: Some(&off),
        ..Change::default()
    })
    .await;
    let result = web.use_tool("Go", TOOLS[0], json!({"words": "a"})).await;
    assert_eq!(result["output"], "There is no tool \"web__search\".");

    // An empty variable is no key.
    let web = Web::new(format, |web, _| web.exa_api_key = Some(Secret::new("")));
    let web = web.await;
    web.reply(said(format, "Hi."));
    web.say("Hello").await;
    assert_eq!(web.offered(0), Vec::<String>::new());
}
