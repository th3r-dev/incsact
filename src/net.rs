//! Shared config, the guarded HTTP client, and capped fetching.

use std::sync::Arc;
use std::time::Duration;

use reqwest::redirect::Policy;
use url::Url;

use crate::guard::{self, GuardResolver, Lookup};

pub const MAX_BODY: usize = 5 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageMode {
    /// Replace browser images with their OCR text.
    Ocr,
    /// Keep the image and add its OCR text.
    Both,
}

#[derive(Clone)]
pub struct Config {
    pub timeout: Duration,
    pub max_content: usize,
    pub browser_url: Option<String>,
    pub ocr_url: Option<String>,
    /// Self-hosted SearXNG, tried before the scraped engines.
    pub searxng_url: Option<String>,
    pub image_mode: ImageMode,
    /// Test-only: lets in-process fixture sites on loopback serve happy paths.
    pub allow_private: bool,
    pub lookup: Lookup,
    pub bing_base: String,
    pub ddg_base: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            max_content: 20_000,
            browser_url: None,
            ocr_url: None,
            searxng_url: None,
            image_mode: ImageMode::Ocr,
            allow_private: false,
            lookup: guard::system_lookup(),
            bing_base: "https://www.bing.com".into(),
            ddg_base: "https://html.duckduckgo.com".into(),
        }
    }
}

impl Config {
    pub fn from_env() -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        let mut c = Self::default();
        if let Some(ms) = env("INCSACT_TIMEOUT_MS").and_then(|v| v.parse().ok()) {
            c.timeout = Duration::from_millis(ms);
        }
        if let Some(n) = env("INCSACT_MAX_CONTENT").and_then(|v| v.parse().ok()) {
            c.max_content = n;
        }
        c.browser_url = env("INCSACT_BROWSER_URL");
        c.ocr_url = env("INCSACT_OCR_URL");
        c.searxng_url = env("INCSACT_SEARXNG_URL");
        if env("INCSACT_IMAGE_MODE").as_deref() == Some("both") {
            c.image_mode = ImageMode::Both;
        }
        c
    }

    /// Client for untrusted URLs: guarded resolver, guarded redirects, no proxy.
    pub fn guarded_client(&self) -> reqwest::Client {
        let allow = self.allow_private;
        reqwest::Client::builder()
            .dns_resolver(Arc::new(GuardResolver {
                lookup: self.lookup.clone(),
                allow_private: allow,
            }))
            .no_proxy()
            .redirect(Policy::custom(move |attempt| {
                match redirect_check(attempt.url(), attempt.previous().len(), allow) {
                    Ok(()) => attempt.follow(),
                    Err(e) => attempt.error(e),
                }
            }))
            .timeout(self.timeout)
            .connect_timeout(self.timeout.min(Duration::from_secs(5)))
            .user_agent(USER_AGENT)
            .build()
            .expect("reqwest client")
    }
}

/// Each redirect hop: hop limit plus the literal-host check. Named hosts on the new hop go
/// through the guarded resolver like any other connection.
pub fn redirect_check(next: &Url, hops_so_far: usize, allow_private: bool) -> Result<(), String> {
    if hops_so_far >= MAX_REDIRECTS {
        return Err(format!("blocked: more than {MAX_REDIRECTS} redirects"));
    }
    guard::check_url(next, allow_private)
}

pub struct Fetched {
    pub final_url: String,
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
}

/// GET a URL through the guarded client, reading at most `MAX_BODY` bytes.
pub async fn fetch(
    client: &reqwest::Client,
    url: &str,
    allow_private: bool,
) -> Result<Fetched, String> {
    let parsed = Url::parse(url).map_err(|e| format!("invalid URL: {e}"))?;
    guard::check_url(&parsed, allow_private)?;
    let resp = client
        .get(parsed)
        .header(
            "Accept",
            "text/html,application/xhtml+xml,image/*;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9,th;q=0.8")
        .send()
        .await
        .map_err(describe)?;
    read_capped(resp).await
}

pub async fn read_capped(mut resp: reqwest::Response) -> Result<Fetched, String> {
    let final_url = resp.url().to_string();
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if resp.content_length().is_some_and(|n| n as usize > MAX_BODY) {
        return Err(format!(
            "body larger than the {} MB cap",
            MAX_BODY / 1024 / 1024
        ));
    }
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(describe)? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err(format!(
                "body larger than the {} MB cap",
                MAX_BODY / 1024 / 1024
            ));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Fetched {
        final_url,
        status,
        content_type,
        body,
    })
}

/// reqwest hides the root cause (e.g. our "blocked:" message) inside the error chain.
pub fn describe(e: reqwest::Error) -> String {
    let mut msg = e.to_string();
    let mut src: Option<&dyn std::error::Error> = std::error::Error::source(&e);
    while let Some(s) = src {
        msg = format!("{msg}: {s}");
        src = s.source();
    }
    msg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t19_redirect_hop_to_private_is_refused() {
        let private = Url::parse("http://127.0.0.1/admin").unwrap();
        let metadata = Url::parse("http://169.254.169.254/latest/meta-data/").unwrap();
        let public = Url::parse("https://example.com/next").unwrap();
        assert!(redirect_check(&private, 1, false).is_err());
        assert!(redirect_check(&metadata, 0, false).is_err());
        assert!(redirect_check(&public, 2, false).is_ok());
        assert!(
            redirect_check(&public, MAX_REDIRECTS, false)
                .unwrap_err()
                .contains("redirects")
        );
    }
}
