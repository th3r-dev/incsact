//! Search engines over plain HTTP, their parsers, and the relevance gate (FR-1).

use base64::Engine as _;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;
use url::Url;

use crate::net::{self, Config};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug)]
pub enum Engine {
    Bing,
    DuckDuckGo,
}

impl Engine {
    pub const HTTP_ORDER: [Engine; 2] = [Engine::Bing, Engine::DuckDuckGo];

    pub fn name(self) -> &'static str {
        match self {
            Engine::Bing => "bing",
            Engine::DuckDuckGo => "duckduckgo",
        }
    }

    pub fn search_url(self, cfg: &Config, query: &str) -> String {
        let q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
        match self {
            Engine::Bing => format!("{}/search?q={q}&count=10", cfg.bing_base),
            Engine::DuckDuckGo => format!("{}/html/?q={q}", cfg.ddg_base),
        }
    }

    pub fn parse(self, html: &str) -> Vec<Hit> {
        match self {
            Engine::Bing => parse_bing(html),
            Engine::DuckDuckGo => parse_ddg(html),
        }
    }
}

/// One engine over plain HTTP. `Err` = this engine yields nothing, with the reason.
pub async fn http_search(
    cfg: &Config,
    client: &reqwest::Client,
    engine: Engine,
    query: &str,
    limit: usize,
) -> Result<Vec<Hit>, String> {
    // Bing serves unrelated pages to requests without browser navigation headers (SRS A14).
    let resp = client
        .get(engine.search_url(cfg, query))
        .header(
            "Accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        )
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Sec-Fetch-Dest", "document")
        .header("Sec-Fetch-Mode", "navigate")
        .header("Sec-Fetch-Site", "none")
        .header("Upgrade-Insecure-Requests", "1")
        .send()
        .await
        .map_err(net::describe)?;
    let page = net::read_capped(resp).await?;
    if page.status != 200 {
        return Err(format!("HTTP {}", page.status));
    }
    accept(
        query,
        engine.parse(&String::from_utf8_lossy(&page.body)),
        limit,
    )
}

/// Apply the relevance gate and the limit to parsed hits.
pub fn accept(query: &str, hits: Vec<Hit>, limit: usize) -> Result<Vec<Hit>, String> {
    if hits.is_empty() {
        return Err("no results parsed (blocked, challenge page or changed markup)".into());
    }
    if !relevant(query, &hits) {
        return Err(format!(
            "{} results, but fewer than half mention the query",
            hits.len()
        ));
    }
    Ok(hits.into_iter().take(limit).collect())
}

fn sel(s: &str) -> Selector {
    Selector::parse(s).expect("static selector")
}

fn text(el: Option<ElementRef<'_>>) -> String {
    el.map(|e| {
        e.text()
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    })
    .unwrap_or_default()
}

pub fn parse_bing(html: &str) -> Vec<Hit> {
    let doc = Html::parse_document(html);
    let (algo, link, cap) = (
        sel("li.b_algo"),
        sel("h2 a"),
        sel(".b_caption p, p.b_lineclamp2, p"),
    );
    let mut out: Vec<Hit> = Vec::new();
    for li in doc.select(&algo) {
        let Some(a) = li.select(&link).next() else {
            continue;
        };
        let Some(url) = a.value().attr("href").and_then(unwrap_bing) else {
            continue;
        };
        push(
            &mut out,
            Hit {
                title: text(Some(a)),
                url,
                description: text(li.select(&cap).next()),
            },
        );
    }
    out
}

/// Bing wraps links as `/ck/a?...&u=a1<base64url(target)>`.
pub fn unwrap_bing(href: &str) -> Option<String> {
    let u = Url::parse(href).ok()?;
    if u.host_str().is_some_and(|h| h.ends_with("bing.com")) && u.path().starts_with("/ck/") {
        let enc = u.query_pairs().find(|(k, _)| k == "u")?.1;
        let b64 = enc.strip_prefix("a1")?;
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(b64.trim_end_matches('='))
            .ok()?;
        return web_url(&String::from_utf8(raw).ok()?);
    }
    web_url(href)
}

/// Self-hosted SearXNG JSON API (first engine when configured). It lives on an internal
/// network, so it takes the internal client, not the guarded one.
pub async fn searxng_search(
    client: &reqwest::Client,
    base: &str,
    query: &str,
    limit: usize,
) -> Result<Vec<Hit>, String> {
    let q: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    let resp = client
        .get(format!(
            "{}/search?q={q}&format=json&safesearch=0",
            base.trim_end_matches('/')
        ))
        .timeout(std::time::Duration::from_secs(12))
        .send()
        .await
        .map_err(net::describe)?;
    let page = net::read_capped(resp).await?;
    if page.status != 200 {
        return Err(format!("HTTP {}", page.status));
    }
    accept(
        query,
        parse_searxng(&String::from_utf8_lossy(&page.body)),
        limit,
    )
}

pub fn parse_searxng(json: &str) -> Vec<Hit> {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut out: Vec<Hit> = Vec::new();
    for r in v["results"].as_array().into_iter().flatten() {
        let Some(url) = r["url"].as_str().and_then(web_url) else {
            continue;
        };
        let title = r["title"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let description = r["content"]
            .as_str()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        push(
            &mut out,
            Hit {
                title,
                url,
                description,
            },
        );
    }
    out
}

pub fn parse_ddg(html: &str) -> Vec<Hit> {
    let doc = Html::parse_document(html);
    let (result, link, snip) = (sel(".result"), sel("a.result__a"), sel(".result__snippet"));
    let mut out: Vec<Hit> = Vec::new();
    for r in doc.select(&result) {
        let Some(a) = r.select(&link).next() else {
            continue;
        };
        let Some(url) = a.value().attr("href").and_then(unwrap_ddg) else {
            continue;
        };
        push(
            &mut out,
            Hit {
                title: text(Some(a)),
                url,
                description: text(r.select(&snip).next()),
            },
        );
    }
    out
}

/// DuckDuckGo wraps links as `//duckduckgo.com/l/?uddg=<urlencoded target>`.
pub fn unwrap_ddg(href: &str) -> Option<String> {
    let abs = if href.starts_with("//") {
        format!("https:{href}")
    } else {
        href.to_string()
    };
    let u = Url::parse(&abs).ok()?;
    if u.host_str().is_some_and(|h| h.ends_with("duckduckgo.com")) && u.path().starts_with("/l/") {
        return web_url(&u.query_pairs().find(|(k, _)| k == "uddg")?.1);
    }
    web_url(&abs)
}

fn web_url(s: &str) -> Option<String> {
    let u = Url::parse(s).ok()?;
    matches!(u.scheme(), "http" | "https").then(|| u.to_string())
}

fn push(out: &mut Vec<Hit>, hit: Hit) {
    if !hit.title.is_empty() && !out.iter().any(|h| h.url == hit.url) {
        out.push(hit);
    }
}

/// At least half the hits mention a query term (title or description).
pub fn relevant(query: &str, hits: &[Hit]) -> bool {
    let terms = terms(query);
    if terms.is_empty() || hits.is_empty() {
        return !hits.is_empty();
    }
    let matching = hits
        .iter()
        .filter(|h| {
            let hay = format!("{} {}", h.title, h.description).to_lowercase();
            terms.iter().any(|t| hay.contains(t.as_str()))
        })
        .count();
    matching * 2 >= hits.len()
}

/// Lowercased terms of 2+ chars. Thai has no spaces, so long non-ASCII terms also
/// contribute 4-char windows (step 2) that can match a segment of a title.
fn terms(query: &str) -> Vec<String> {
    let mut out = Vec::new();
    for w in query.split_whitespace().map(str::to_lowercase) {
        let chars: Vec<char> = w.chars().collect();
        if chars.len() < 2 {
            continue;
        }
        if !w.is_ascii() && chars.len() > 6 {
            for start in (0..=chars.len() - 4).step_by(2) {
                out.push(chars[start..start + 4].iter().collect());
            }
        }
        out.push(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/tests/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn t1_bing_relevant_fixture() {
        let hits = parse_bing(&fixture("bing_relevant.html"));
        assert!(hits.len() >= 5, "got {}", hits.len());
        assert_eq!(hits[0].url, "https://tokio.rs/");
        assert!(hits[0].title.contains("Tokio"));
        assert!(!hits[0].description.is_empty());
        assert!(hits.iter().all(|h| !h.url.contains("bing.com/ck/")));
        assert!(accept("tokio rust async runtime", hits, 5).is_ok());
    }

    #[test]
    fn t2_bing_irrelevant_fixture_fails_gate() {
        let hits = parse_bing(&fixture("bing_irrelevant.html"));
        assert!(!hits.is_empty());
        let err = accept("rust programming language", hits, 5).unwrap_err();
        assert!(err.contains("fewer than half"), "{err}");
    }

    #[test]
    fn t3_unwrap_bing_link() {
        let href = "https://www.bing.com/ck/a?!&&p=abc&u=a1aHR0cHM6Ly90b2tpby5ycy8&ntb=1";
        assert_eq!(unwrap_bing(href).as_deref(), Some("https://tokio.rs/"));
        assert_eq!(
            unwrap_bing("https://example.com/x").as_deref(),
            Some("https://example.com/x")
        );
        assert_eq!(unwrap_bing("javascript:alert(1)"), None);
    }

    #[test]
    fn t4_ddg_fixture() {
        let hits = parse_ddg(&fixture("ddg_results.html"));
        assert!(hits.len() >= 3, "got {}", hits.len());
        assert_eq!(hits[0].url, "https://tokio.rs/");
        assert!(hits[0].description.contains("runtime"));
    }

    #[test]
    fn t34_searxng_json_fixture() {
        let hits = parse_searxng(&fixture("searxng.json"));
        assert!(hits.len() >= 5, "got {}", hits.len());
        assert_eq!(hits[0].url, "https://tokio.rs/");
        assert!(accept("tokio rust async runtime", hits, 5).is_ok());
        assert!(parse_searxng("not json").is_empty());
        assert!(parse_searxng(r#"{"results":[{"url":"javascript:x","title":"t"}]}"#).is_empty());
    }

    #[test]
    fn t5_challenge_page_yields_nothing() {
        assert!(parse_ddg(&fixture("ddg_challenge.html")).is_empty());
        assert!(accept("anything", vec![], 5).is_err());
    }

    #[test]
    fn t6_thai_relevance() {
        let hit = |t: &str| Hit {
            title: t.into(),
            url: "https://x.th/".into(),
            description: String::new(),
        };
        let hits = vec![
            hit("ภาษาโปรแกรมมิ่ง Rust เบื้องต้น"),
            hit("เรียนเขียนโปรแกรม"),
            hit("unrelated"),
        ];
        assert!(relevant("ภาษาโปรแกรม", &hits));
        assert!(!relevant("ภาษาโปรแกรม", &[hit("ข่าววันนี้"), hit("weather")]));
    }
}
