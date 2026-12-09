//! Live probe used by `scripts/e2e.sh`. Talks MCP to a running incsact and writes evidence.
//!
//!   cargo run --release --example probe -- <mcp-url> live   # L-1, L-2 (fixed live set)
//!   cargo run --release --example probe -- <mcp-url> stack  # L-3 to L-6 (needs browser + OCR)
//!
//! Evidence goes to target/evidence/<mode>.json; exit code 1 when a bar is missed.

use std::time::Instant;

use base64::Engine as _;
use rmcp::ServiceExt;
use rmcp::model::CallToolRequestParams;
use rmcp::transport::StreamableHttpClientTransport;
use serde_json::{Value, json};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (url, mode) = (
        args.first().expect("mcp url"),
        args.get(1).map_or("live", String::as_str),
    );
    let client = ().serve(StreamableHttpClientTransport::from_uri(url.as_str())).await?;
    let call = |name: &'static str, a: Value| {
        let c = client.peer().clone();
        async move {
            let Value::Object(m) = a else { unreachable!() };
            let t = Instant::now();
            let r = c
                .call_tool(CallToolRequestParams::new(name).with_arguments(m))
                .await;
            let ms = t.elapsed().as_millis() as u64;
            match r {
                Ok(r) => {
                    let text = r
                        .content
                        .iter()
                        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let images = r.content.iter().filter(|c| c.as_image().is_some()).count();
                    (r.is_error != Some(true), text, images, ms)
                }
                Err(e) => (false, e.to_string(), 0, ms),
            }
        }
    };

    let mut pass = true;
    let evidence = if mode == "live" {
        // L-1: fixed queries over plain HTTP.
        let mut rows = Vec::new();
        let mut lat = Vec::new();
        for q in std::fs::read_to_string(format!("{ROOT}/tests/live/queries.txt"))?
            .lines()
            .filter(|l| !l.is_empty())
        {
            let (ok, text, _, ms) = call(
                "get-web-search-summaries",
                json!({ "query": q, "limit": 5 }),
            )
            .await;
            let v: Value = serde_json::from_str(&text).unwrap_or(json!({}));
            let engine = v["engine"].as_str().unwrap_or("none").to_string();
            let http_ok = ok && !engine.starts_with("browser");
            lat.push(ms);
            println!(
                "{} {:>5}ms {:<14} {q}",
                if http_ok { "PASS" } else { "MISS" },
                ms,
                engine
            );
            rows.push(json!({ "query": q, "ok": ok, "httpOnly": http_ok, "engine": engine, "ms": ms,
                              "first": v["results"][0]["url"], "error": if ok { Value::Null } else { json!(text) } }));
        }
        lat.sort_unstable();
        let pct = |p: f64| lat[((lat.len() as f64 - 1.0) * p).round() as usize];
        let http_ok = rows.iter().filter(|r| r["httpOnly"] == true).count();
        let any_ok = rows.iter().filter(|r| r["ok"] == true).count();
        let mut engines = std::collections::BTreeMap::<String, usize>::new();
        for r in &rows {
            *engines
                .entry(r["engine"].as_str().unwrap_or("none").into())
                .or_default() += 1;
        }
        // L-2: fixed URLs over plain HTTP (no browser configured in this run).
        let mut pages = Vec::new();
        for u in std::fs::read_to_string(format!("{ROOT}/tests/live/urls.txt"))?
            .lines()
            .filter(|l| !l.is_empty())
        {
            let (ok, text, _, ms) = call("get-single-web-page-content", json!({ "url": u })).await;
            let v: Value = serde_json::from_str(&text).unwrap_or(json!({}));
            let chars = v["content"].as_str().map_or(0, |c| c.chars().count());
            let good = ok && chars >= 500 && v["fetchedVia"] == "http";
            println!(
                "{} {:>5}ms {:>6} chars {u}",
                if good { "PASS" } else { "MISS" },
                ms,
                chars
            );
            pages.push(json!({ "url": u, "ok": good, "chars": chars, "ms": ms, "error": if ok { Value::Null } else { json!(text) } }));
        }
        let pages_ok = pages.iter().filter(|p| p["ok"] == true).count();
        let n = rows.len();
        println!(
            "\nL-1 search over HTTP: {http_ok}/{n} ({}%), any path {any_ok}/{n}; p50 {} ms, p95 {} ms; engines {engines:?}",
            http_ok * 100 / n,
            pct(0.5),
            pct(0.95)
        );
        println!(
            "L-2 pages over HTTP: {pages_ok}/{} ({}%)",
            pages.len(),
            pages_ok * 100 / pages.len()
        );
        pass = http_ok * 10 >= n * 7 && pages_ok * 10 >= pages.len() * 7;
        json!({ "L-1": { "httpOnly": http_ok, "anyPath": any_ok, "total": n, "p50ms": pct(0.5), "p95ms": pct(0.95),
                         "engines": engines, "rows": rows },
                "L-2": { "ok": pages_ok, "total": pages.len(), "rows": pages }, "pass": pass })
    } else {
        let mut out = serde_json::Map::new();
        let mut check = |id: &str, ok: bool, detail: Value| {
            println!("{} {id} {detail}", if ok { "PASS" } else { "FAIL" });
            pass &= ok;
            out.insert(id.into(), json!({ "pass": ok, "detail": detail }));
        };
        let tools = client.list_all_tools().await?;
        let names: Vec<String> = tools.iter().map(|t| t.name.to_string()).collect();
        check(
            "L-4a tools",
            names.iter().any(|n| n == "browser_navigate"),
            json!(names.len()),
        );
        // L-3: a page that is empty without JavaScript.
        let (ok, text, _, ms) = call(
            "get-single-web-page-content",
            json!({ "url": "https://quotes.toscrape.com/js/" }),
        )
        .await;
        let v: Value = serde_json::from_str(&text).unwrap_or(json!({}));
        check(
            "L-3 browser fallback",
            ok && v["fetchedVia"] == "browser",
            json!({ "via": v["fetchedVia"], "ms": ms, "err": if ok { Value::Null } else { json!(text) } }),
        );
        // L-4: proxied browser tools.
        let (ok, text, _, _) =
            call("browser_navigate", json!({ "url": "https://example.com/" })).await;
        check(
            "L-4b navigate",
            ok,
            json!(text.chars().take(120).collect::<String>()),
        );
        let (ok, text, _, _) = call("browser_snapshot", json!({})).await;
        check(
            "L-4c snapshot",
            ok && text.contains("Example Domain"),
            json!(text.chars().take(120).collect::<String>()),
        );
        let (ok, text, _, _) = call(
            "browser_navigate",
            json!({ "url": "http://169.254.169.254/" }),
        )
        .await;
        check(
            "L-4d navigate guard",
            !ok && text.contains("blocked"),
            json!(text),
        );
        // L-5: screenshot comes back as text.
        let (ok, text, images, _) = call("browser_take_screenshot", json!({})).await;
        check(
            "L-5 screenshot OCR",
            ok && images == 0 && text.contains("documentation examples"),
            json!({ "images": images, "text": text.chars().rev().take(300).collect::<String>().chars().rev().collect::<String>() }),
        );
        // L-6: OCR accuracy on the fixture through the OCR container.
        let png = std::fs::read(format!("{ROOT}/tests/fixtures/ocr_en_th.png"))?;
        let (ok, text, _, ms) = call(
            "ocr-image",
            json!({ "base64": base64::engine::general_purpose::STANDARD.encode(png) }),
        )
        .await;
        let v: Value = serde_json::from_str(&text).unwrap_or(json!({}));
        let t = v["text"].as_str().unwrap_or_default();
        let words =
            "The quick brown fox jumps over the lazy dog Incsact reads text from images for agents";
        let found = words.split(' ').filter(|w| t.contains(w)).count();
        let thai = ["สวัสดี", "ทดสอบ", "ราคา"].iter().all(|k| t.contains(k));
        check(
            "L-6 OCR accuracy",
            ok && found * 10 >= 15 * 9 && thai,
            json!({ "englishWords": format!("{found}/15"), "thaiKeywords": thai, "ms": ms, "confidence": v["confidence"], "err": if ok { Value::Null } else { json!(text) } }),
        );
        Value::Object(out)
    };
    std::fs::create_dir_all(format!("{ROOT}/target/evidence"))?;
    std::fs::write(
        format!("{ROOT}/target/evidence/{mode}.json"),
        serde_json::to_string_pretty(&evidence)?,
    )?;
    client.cancel().await?;
    std::process::exit(if pass { 0 } else { 1 });
}
