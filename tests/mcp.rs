//! Integration tests: incsact over streamable HTTP against an in-process fixture site, a fake
//! playwright-mcp upstream and a fake OCR worker. No live network. IDs match TEST_PLAN.md.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use incsact::net::{Config, ImageMode};
use incsact::server::{Ctx, http_app};
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ContentBlock, ServerCapabilities, ServerConfig,
};
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_server::StreamableHttpServerConfig;
use rmcp::{ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use serde_json::{Value, json};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");

fn fixture(name: &str) -> String {
    std::fs::read_to_string(format!("{FIX}{name}")).unwrap()
}

async fn serve(router: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, router).await.unwrap() });
    format!("http://{addr}")
}

const ARTICLE: &str = "<html><head><title>Fixture Article</title></head><body><nav>menu</nav><article>\
<p>This fixture article has plenty of words so that it clears the thin-page threshold easily. \
It talks about incsact, a research server, and how it extracts the main text of a page while it \
drops navigation, scripts and footers that would only waste an agent's context window.</p></article>\
<footer>footer</footer></body></html>";

/// Fixture site: pages, failure modes, an image and fake engine endpoints.
async fn fixture_site() -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let b = base.clone();
    let ddg_dynamic = move || {
        let b = b.clone();
        async move {
            Html(format!(
                r#"<div class="result"><a class="result__a" href="{b}/article">fixture article one</a><a class="result__snippet">fixture</a></div>
                <div class="result"><a class="result__a" href="{b}/500">fixture broken page</a><a class="result__snippet">fixture</a></div>
                <div class="result"><a class="result__a" href="{b}/slow">fixture slow page</a><a class="result__snippet">fixture</a></div>"#
            ))
        }
    };
    let png = std::fs::read(format!("{FIX}ocr_en_th.png")).unwrap();
    let router = Router::new()
        .route("/article", get(|| async { Html(ARTICLE) }))
        .route(
            "/thin",
            get(|| async {
                Html("<html><body><div id=app></div><script>render()</script></body></html>")
            }),
        )
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Html(ARTICLE)
            }),
        )
        .route(
            "/500",
            get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "boom") }),
        )
        .route("/403", get(|| async { (StatusCode::FORBIDDEN, "no") }))
        .route("/big", get(|| async { "x".repeat(6 * 1024 * 1024) }))
        .route(
            "/image.png",
            get(move || {
                let png = png.clone();
                async move { ([(header::CONTENT_TYPE, "image/png")], png) }
            }),
        )
        .route(
            "/bing500/search",
            get(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "down") }),
        )
        .route(
            "/bingjunk/search",
            get(|| async { Html(fixture("bing_irrelevant.html")) }),
        )
        .route(
            "/ddgstatic/html/",
            get(|| async { Html(fixture("ddg_results.html")) }),
        )
        .route(
            "/ddgblocked/html/",
            get(|| async { (StatusCode::ACCEPTED, Html(fixture("ddg_challenge.html"))) }),
        )
        .route("/ddgdyn/html/", get(ddg_dynamic))
        .route(
            "/searx/search",
            get(
                |q: axum::extract::Query<std::collections::HashMap<String, String>>| async move {
                    assert_eq!(q.get("format").map(String::as_str), Some("json"));
                    (
                        [(header::CONTENT_TYPE, "application/json")],
                        fixture("searxng.json"),
                    )
                },
            ),
        )
        .route(
            "/searxdown/search",
            get(|| async { (StatusCode::BAD_GATEWAY, "down") }),
        );
    tokio::spawn(async move { axum::serve(l, router).await.unwrap() });
    base
}

// ---- fake playwright-mcp upstream ----

#[derive(Clone)]
#[allow(dead_code)] // tool_router is read by #[tool_handler]
struct FakeBrowser {
    last_url: Arc<Mutex<String>>,
    navigations: Arc<AtomicUsize>,
    tool_router: ToolRouter<Self>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct NavArgs {
    url: String,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct EvalArgs {
    function: String,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct NoArgs {}

#[tool_router]
impl FakeBrowser {
    #[tool(description = "Navigate to a URL")]
    fn browser_navigate(&self, Parameters(a): Parameters<NavArgs>) -> String {
        self.navigations.fetch_add(1, Ordering::SeqCst);
        *self.last_url.lock().unwrap() = a.url.clone();
        format!("### Page\n- Page URL: {}", a.url)
    }

    #[tool(description = "Evaluate JavaScript")]
    fn browser_evaluate(&self, Parameters(a): Parameters<EvalArgs>) -> String {
        let url = self.last_url.lock().unwrap().clone();
        let html = if url.contains("/search?") {
            fixture("bing_relevant.html")
        } else {
            format!(
                "<html><title>Rendered</title><body><main><p>{}</p></main></body></html>",
                "Rendered by JavaScript in a real browser. ".repeat(20)
            )
        };
        let value = if a.function.contains("location.href") {
            json!({ "url": url, "html": html })
        } else {
            json!(html)
        };
        format!(
            "### Result\n```json\n{}\n```\n### Ran Playwright code\n```js\nawait page.evaluate()\n```",
            value
        )
    }

    #[tool(description = "Accessibility snapshot")]
    fn browser_snapshot(&self, Parameters(_a): Parameters<NoArgs>) -> String {
        "SNAPSHOT of the page".into()
    }

    #[tool(description = "Take a screenshot")]
    fn browser_take_screenshot(&self, Parameters(_a): Parameters<NoArgs>) -> CallToolResult {
        let png = std::fs::read(format!("{FIX}ocr_en_th.png")).unwrap();
        CallToolResult::success(vec![
            ContentBlock::text("Took the screenshot"),
            ContentBlock::image(
                base64::engine::general_purpose::STANDARD.encode(png),
                "image/png",
            ),
        ])
    }
}

#[tool_handler]
impl ServerHandler for FakeBrowser {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

async fn fake_browser() -> (String, Arc<AtomicUsize>) {
    let navigations = Arc::new(AtomicUsize::new(0));
    let fb = FakeBrowser {
        last_url: Arc::new(Mutex::new(String::new())),
        navigations: navigations.clone(),
        tool_router: FakeBrowser::tool_router(),
    };
    use rmcp::transport::streamable_http_server::{
        StreamableHttpService, session::local::LocalSessionManager,
    };
    let svc: StreamableHttpService<FakeBrowser, LocalSessionManager> = StreamableHttpService::new(
        move || Ok(fb.clone()),
        Default::default(),
        StreamableHttpServerConfig::default(),
    );
    (
        format!(
            "{}/mcp",
            serve(Router::new().route_service("/mcp", svc)).await
        ),
        navigations,
    )
}

async fn fake_ocr() -> String {
    async fn ocr(
        State(()): State<()>,
        axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
        body: axum::body::Bytes,
    ) -> impl IntoResponse {
        if incsact::ocr::validate(&body).is_err() {
            return (StatusCode::BAD_REQUEST, "incsact sent an invalid image").into_response();
        }
        // The real worker checks this allowlist; '+' must survive query-string decoding.
        if q.get("lang").map(String::as_str) != Some("eng+tha") {
            return (
                StatusCode::BAD_REQUEST,
                format!("lang mangled in transit: {q:?}"),
            )
                .into_response();
        }
        Json(json!({ "text": "FAKE OCR TEXT", "confidence": 91.0 })).into_response()
    }
    serve(Router::new().route("/ocr", post(ocr)).with_state(())).await
}

// ---- harness ----

struct Harness {
    client: RunningService<RoleClient, ()>,
}

impl Harness {
    async fn new(cfg: Config) -> Self {
        let base = serve(http_app(
            Ctx::new(cfg),
            StreamableHttpServerConfig::default(),
        ))
        .await;
        let client = ()
            .serve(StreamableHttpClientTransport::from_uri(format!(
                "{base}/mcp"
            )))
            .await
            .unwrap();
        Self { client }
    }

    async fn tools(&self) -> Vec<String> {
        self.client
            .list_all_tools()
            .await
            .unwrap()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect()
    }

    async fn call_raw(
        &self,
        name: &str,
        args: Value,
    ) -> Result<CallToolResult, rmcp::ServiceError> {
        let Value::Object(m) = args else {
            panic!("args must be an object")
        };
        self.client
            .call_tool(CallToolRequestParams::new(name.to_string()).with_arguments(m))
            .await
    }

    /// (is_error, text of all text blocks, number of image blocks)
    async fn call(&self, name: &str, args: Value) -> (bool, String, usize) {
        let r = self.call_raw(name, args).await.unwrap();
        let text = r
            .content
            .iter()
            .filter_map(|c| c.as_text().map(|t| t.text.clone()))
            .collect::<Vec<_>>()
            .join("\n");
        let images = r.content.iter().filter(|c| c.as_image().is_some()).count();
        (r.is_error == Some(true), text, images)
    }

    async fn json(&self, name: &str, args: Value) -> Value {
        let (err, text, _) = self.call(name, args).await;
        assert!(!err, "{name} failed: {text}");
        serde_json::from_str(&text).unwrap()
    }
}

fn cfg(site: &str) -> Config {
    Config {
        timeout: Duration::from_secs(2),
        allow_private: true,
        bing_base: format!("{site}/bing500"),
        ddg_base: format!("{site}/ddgstatic"),
        ..Config::default()
    }
}

const LOCAL_TOOLS: [&str; 4] = [
    "full-web-search",
    "get-single-web-page-content",
    "get-web-search-summaries",
    "ocr-image",
];

#[tokio::test]
async fn t31_t23_lists_local_tools_without_browser() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    assert_eq!(h.tools().await, LOCAL_TOOLS);
    // T-23: browser configured but unreachable.
    let h = Harness::new(Config {
        browser_url: Some("http://127.0.0.1:1/mcp".into()),
        ..cfg(&site)
    })
    .await;
    assert_eq!(h.tools().await, LOCAL_TOOLS);
}

#[tokio::test]
async fn t7_falls_through_to_next_engine() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    let v = h
        .json(
            "get-web-search-summaries",
            json!({ "query": "tokio rust runtime", "limit": 2 }),
        )
        .await;
    assert_eq!(v["engine"], "duckduckgo");
    assert_eq!(v["results"].as_array().unwrap().len(), 2);
    assert_eq!(v["results"][0]["url"], "https://tokio.rs/");
    // Irrelevant Bing answer also falls through.
    let h = Harness::new(Config {
        bing_base: format!("{site}/bingjunk"),
        ..cfg(&site)
    })
    .await;
    let v = h
        .json(
            "get-web-search-summaries",
            json!({ "query": "tokio rust runtime" }),
        )
        .await;
    assert_eq!(v["engine"], "duckduckgo");
}

#[tokio::test]
async fn t35_searxng_first_then_fallback() {
    let site = fixture_site().await;
    let h = Harness::new(Config {
        searxng_url: Some(format!("{site}/searx")),
        ..cfg(&site)
    })
    .await;
    let v = h
        .json(
            "get-web-search-summaries",
            json!({ "query": "tokio rust async runtime", "limit": 3 }),
        )
        .await;
    assert_eq!(v["engine"], "searxng");
    assert_eq!(v["results"][0]["url"], "https://tokio.rs/");
    // SearXNG down: the scraped engines still answer.
    let h = Harness::new(Config {
        searxng_url: Some(format!("{site}/searxdown")),
        ..cfg(&site)
    })
    .await;
    let v = h
        .json(
            "get-web-search-summaries",
            json!({ "query": "tokio rust runtime" }),
        )
        .await;
    assert_eq!(v["engine"], "duckduckgo");
}

#[tokio::test]
async fn t8_all_engines_fail_without_browser() {
    let site = fixture_site().await;
    let h = Harness::new(Config {
        ddg_base: format!("{site}/ddgblocked"),
        ..cfg(&site)
    })
    .await;
    let (err, text, _) = h
        .call("get-web-search-summaries", json!({ "query": "tokio rust" }))
        .await;
    assert!(err);
    for part in [
        "bing: HTTP 500",
        "duckduckgo: HTTP 202",
        "browser: not configured",
    ] {
        assert!(text.contains(part), "missing '{part}' in: {text}");
    }
}

#[tokio::test]
async fn t9_browser_search_fallback() {
    let site = fixture_site().await;
    let (browser, _) = fake_browser().await;
    let h = Harness::new(Config {
        ddg_base: format!("{site}/ddgblocked"),
        browser_url: Some(browser),
        ..cfg(&site)
    })
    .await;
    let v = h
        .json(
            "get-web-search-summaries",
            json!({ "query": "tokio rust async runtime", "limit": 3 }),
        )
        .await;
    assert_eq!(v["engine"], "browser:bing");
    assert_eq!(v["results"][0]["url"], "https://tokio.rs/");
}

#[tokio::test]
async fn t10_t11_full_search_with_partial_failures() {
    let site = fixture_site().await;
    let h = Harness::new(Config {
        ddg_base: format!("{site}/ddgdyn"),
        ..cfg(&site)
    })
    .await;
    let start = std::time::Instant::now();
    let v = h
        .json(
            "full-web-search",
            json!({ "query": "fixture article", "limit": 3 }),
        )
        .await;
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "slow page held up the call"
    );
    let r = v["results"].as_array().unwrap();
    assert_eq!(r.len(), 3);
    assert!(
        r[0]["content"]
            .as_str()
            .unwrap()
            .contains("plenty of words")
    );
    assert_eq!(r[0]["fetchedVia"], "http");
    assert_eq!(r[0]["status"], 200);
    assert!(r[0]["finalUrl"].as_str().unwrap().ends_with("/article"));
    assert!(r[1]["error"].as_str().unwrap().contains("500"), "{}", r[1]);
    assert!(
        r[2]["error"].is_string(),
        "slow page should carry an error: {}",
        r[2]
    );
    // includeContent=false returns summaries only.
    let v = h
        .json(
            "full-web-search",
            json!({ "query": "fixture article", "includeContent": false }),
        )
        .await;
    assert!(v["results"][0].get("content").is_none());
}

#[tokio::test]
async fn t4_page_content_and_truncation() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    let v = h
        .json(
            "get-single-web-page-content",
            json!({ "url": format!("{site}/article"), "maxContentLength": 40 }),
        )
        .await;
    assert_eq!(v["title"], "Fixture Article");
    assert_eq!(v["content"].as_str().unwrap().chars().count(), 40);
    assert!(!v["content"].as_str().unwrap().contains("menu"));
}

#[tokio::test]
async fn t14_thin_page_uses_browser() {
    let site = fixture_site().await;
    let (browser, _) = fake_browser().await;
    let h = Harness::new(Config {
        browser_url: Some(browser),
        ..cfg(&site)
    })
    .await;
    let v = h
        .json(
            "get-single-web-page-content",
            json!({ "url": format!("{site}/thin") }),
        )
        .await;
    assert_eq!(v["fetchedVia"], "browser");
    assert!(
        v["content"]
            .as_str()
            .unwrap()
            .contains("Rendered by JavaScript")
    );
}

#[tokio::test]
async fn t15_forbidden_without_browser() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    let (err, text, _) = h
        .call(
            "get-single-web-page-content",
            json!({ "url": format!("{site}/403") }),
        )
        .await;
    assert!(err && text.contains("403"), "{text}");
}

#[tokio::test]
async fn t20_body_cap() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    let (err, text, _) = h
        .call(
            "get-single-web-page-content",
            json!({ "url": format!("{site}/big") }),
        )
        .await;
    assert!(err && text.contains("cap"), "{text}");
}

#[tokio::test]
async fn t6_guard_blocks_private_urls_end_to_end() {
    let site = fixture_site().await;
    let h = Harness::new(Config {
        allow_private: false,
        ..cfg(&site)
    })
    .await;
    for url in [
        format!("{site}/article"),
        "http://169.254.169.254/latest/".into(),
        "file:///etc/passwd".into(),
    ] {
        let (err, text, _) = h
            .call("get-single-web-page-content", json!({ "url": url }))
            .await;
        assert!(err && text.contains("blocked"), "{url}: {text}");
    }
}

#[tokio::test]
async fn t21_t22_proxy_forwards_and_guards() {
    let site = fixture_site().await;
    let (browser, navigations) = fake_browser().await;
    let h = Harness::new(Config {
        browser_url: Some(browser),
        allow_private: false,
        ..cfg(&site)
    })
    .await;
    let tools = h.tools().await;
    for t in LOCAL_TOOLS.iter().chain(&[
        "browser_navigate",
        "browser_snapshot",
        "browser_take_screenshot",
    ]) {
        assert!(tools.iter().any(|x| x == t), "missing {t} in {tools:?}");
    }
    let (err, text, _) = h.call("browser_snapshot", json!({})).await;
    assert!(!err && text.contains("SNAPSHOT"), "{text}");
    let (err, text, _) = h
        .call(
            "browser_navigate",
            json!({ "url": "http://169.254.169.254/" }),
        )
        .await;
    assert!(err && text.contains("blocked"), "{text}");
    let (err, _, _) = h
        .call(
            "browser_navigate",
            json!({ "url": "http://localhost:8930/mcp" }),
        )
        .await;
    assert!(err);
    assert_eq!(
        navigations.load(Ordering::SeqCst),
        0,
        "a blocked URL reached the browser"
    );
}

#[tokio::test]
async fn t26_ocr_unavailable() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    let png = base64::engine::general_purpose::STANDARD
        .encode(std::fs::read(format!("{FIX}ocr_en_th.png")).unwrap());
    let (err, text, _) = h.call("ocr-image", json!({ "base64": png })).await;
    assert!(err && text.contains("OCR unavailable"), "{text}");
}

#[tokio::test]
async fn t8_ocr_image_and_t28_image_urls() {
    let site = fixture_site().await;
    let h = Harness::new(Config {
        ocr_url: Some(fake_ocr().await),
        ..cfg(&site)
    })
    .await;
    let png = base64::engine::general_purpose::STANDARD
        .encode(std::fs::read(format!("{FIX}ocr_en_th.png")).unwrap());
    let v = h.json("ocr-image", json!({ "base64": png })).await;
    assert_eq!(v["text"], "FAKE OCR TEXT");
    let v = h
        .json("ocr-image", json!({ "url": format!("{site}/image.png") }))
        .await;
    assert_eq!(v["text"], "FAKE OCR TEXT");
    let (err, text, _) = h
        .call(
            "ocr-image",
            json!({ "base64": base64::engine::general_purpose::STANDARD.encode("not an image") }),
        )
        .await;
    assert!(err && text.contains("not a supported image"), "{text}");
    assert!(
        h.call_raw("ocr-image", json!({})).await.is_err(),
        "neither url nor base64 must be invalid params"
    );
    // T-28: a page URL that is an image goes to OCR.
    let v = h
        .json(
            "get-single-web-page-content",
            json!({ "url": format!("{site}/image.png") }),
        )
        .await;
    assert_eq!(v["fetchedVia"], "ocr");
    assert_eq!(v["content"], "FAKE OCR TEXT");
}

#[tokio::test]
async fn t29_t30_screenshot_becomes_text() {
    let site = fixture_site().await;
    let (browser, _) = fake_browser().await;
    let ocr = fake_ocr().await;
    let h = Harness::new(Config {
        browser_url: Some(browser.clone()),
        ocr_url: Some(ocr.clone()),
        ..cfg(&site)
    })
    .await;
    let (err, text, images) = h.call("browser_take_screenshot", json!({})).await;
    assert!(
        !err && text.contains("FAKE OCR TEXT") && images == 0,
        "{text} / {images}"
    );
    let h = Harness::new(Config {
        browser_url: Some(browser),
        ocr_url: Some(ocr),
        image_mode: ImageMode::Both,
        ..cfg(&site)
    })
    .await;
    let (_, text, images) = h.call("browser_take_screenshot", json!({})).await;
    assert!(text.contains("FAKE OCR TEXT") && images == 1);
}

#[tokio::test]
async fn t32_invalid_args_then_keeps_serving() {
    let site = fixture_site().await;
    let h = Harness::new(cfg(&site)).await;
    assert!(
        h.call_raw(
            "get-web-search-summaries",
            json!({ "query": "x", "limit": 0 })
        )
        .await
        .is_err()
    );
    // rmcp reports bad arguments as a tool error the model can read and correct.
    let missing = h
        .call_raw("get-web-search-summaries", json!({ "limit": 3 }))
        .await;
    assert!(
        missing.as_ref().map_or(true, |r| r.is_error == Some(true)),
        "{missing:?}"
    );
    assert!(h.call_raw("no-such-tool", json!({})).await.is_err());
    assert_eq!(h.tools().await.len(), 4);
}

#[test]
fn t33_selftest_binary() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_incsact"))
        .arg("--selftest")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(stdout.contains("0 failed"));
}
