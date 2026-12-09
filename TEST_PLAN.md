# Test plan: incsact

Every FR and testable NFR in `SRS.md` has at least one happy-path and one edge test. Offline tests
run with `cargo test`; live and container tests run with `scripts/e2e.sh` and write evidence to
`target/evidence/` (gitignored).

## Offline matrix (`cargo test`)

| Test ID | Req | Scenario | Type | Expected |
|---|---|---|---|---|
| T-1 | FR-1 | Bing fixture (relevant results) parsed | unit `search` | ≥ 5 results; titles, unwrapped target URLs, descriptions |
| T-2 | FR-1 | Bing fixture of irrelevant results (Google sign-in pages for a Rust query) | unit `search` | relevance check fails, so the engine "yields nothing" |
| T-3 | FR-1 | Bing `/ck/a?…&u=a1<base64url>` links | unit `search` | unwrapped to the real target URL |
| T-4 | FR-1 | DuckDuckGo HTML fixture (synthetic, see A14) parsed; `uddg=` redirect unwrapped | unit `search` | ≥ 3 results with target URLs |
| T-34 | FR-13 | Real SearXNG JSON response parsed; junk and non-http URLs dropped | unit `search` | ≥ 5 results, first `https://tokio.rs/` |
| T-35 | FR-13 | SearXNG first; SearXNG down → scraped engines | integration | `engine = "searxng"`, then `"duckduckgo"` |
| T-5 | FR-1 | Challenge/CAPTCHA page (DDG 202 page) | unit `search` | zero results, no panic |
| T-6 | FR-1 | Relevance on Thai query and Thai titles | unit `search` | substring match counts Thai terms |
| T-7 | FR-1/2 | In-process engines: first returns 500, second irrelevant, third good | integration | third engine's results, `engine` names it |
| T-8 | FR-2 | All engines fail, no browser | integration | tool error listing every engine and its reason |
| T-9 | FR-2 | All engines fail, fake browser upstream returns results | integration | browser results, `engine = "browser"` |
| T-10 | FR-3 | `full-web-search` over fixture site; one page 500, one slow | integration | 2 pages with content, failing one carries `error`, slow one times out alone |
| T-11 | FR-3 | Provenance fields present | integration | `finalUrl`, `status`, `fetchedVia` on every page |
| T-12 | FR-4 | Article page with nav/footer/script | unit `extract` | main text only, title extracted |
| T-13 | FR-4 | `maxContentLength` cuts a Thai string | unit `extract` | truncated on a char boundary, no panic |
| T-14 | FR-5 | Thin JS-shell page, fake browser configured | integration | content from browser, `fetchedVia = "browser"` |
| T-15 | FR-5 | 403 page, no browser | integration | tool error with status 403 |
| T-16 | FR-6 | Table of addresses: 127.0.0.1, 10/8, 172.16/12, 192.168/16, 169.254.169.254, 100.64/10, ::1, fc00::/7, fe80::/10, 0.0.0.0, 224/4, ::ffff:127.0.0.1 | unit `guard` | all refused; 1.1.1.1 and 2606:4700:: allowed |
| T-17 | FR-6 | Injected resolver maps `evil.test` → 127.0.0.1 | unit `guard` | connect refused before any socket opens |
| T-18 | FR-6 | `file://`, `ftp://`, `http://[::1]/`, `http://2130706433/` | unit `guard` | refused (scheme or IP literal) |
| T-19 | FR-6 | Public-looking host redirects to `http://127.0.0.1/` (injected resolver) | integration | refused at the redirect hop |
| T-20 | FR-6 | Body larger than 5 MB | integration | stops at the cap, error says so |
| T-21 | FR-6/7 | Proxied `browser_navigate` to `http://169.254.169.254/` | integration | refused, upstream never called |
| T-22 | FR-7 | Fake upstream MCP with 2 browser tools | integration | `tools/list` = local + upstream; call forwards and returns |
| T-23 | FR-7 | Upstream unreachable | integration | `tools/list` still has the 4 local tools |
| T-24 | FR-8 | Fixture PNG (English + Thai lines) via real Tesseract when installed | integration | ≥ 90% English words, every Thai keyword (skipped with a note if `tesseract` is absent) |
| T-25 | FR-8 | 11 MB input; 8000×8000 PNG header; text file posing as PNG | unit `ocr` | each refused with its reason, Tesseract never runs |
| T-26 | FR-8 | OCR not configured | integration | clear "OCR unavailable" tool error |
| T-27 | FR-8 | Worker `lang` = `eng;rm -rf` | unit `ocr` | refused by the language allowlist |
| T-28 | FR-9 | `get-single-web-page-content` on an `image/png` URL with a fake OCR worker | integration | OCR text, `fetchedVia = "ocr"` |
| T-29 | FR-10 | Fake upstream screenshot returns an image block, mode `ocr` | integration | image replaced by OCR text |
| T-30 | FR-10 | Same with mode `both` | integration | image kept plus OCR text |
| T-31 | FR-11 | HTTP server: initialize + `tools/list` over `/mcp` | integration | 4 local tools |
| T-32 | FR-11 | Invalid args (`limit = 0`, missing `query`) | integration | invalid-params error, server keeps serving |
| T-33 | FR-12 | `incsact --selftest` | binary | exit 0, prints each check |

## Live and container matrix (`scripts/e2e.sh`)

| Test ID | Req | Scenario | Expected |
|---|---|---|---|
| L-1 | §7(b), NFR-4 | 30 fixed queries (`tests/live/queries.txt`) over plain HTTP | ≥ 70% relevant; per-engine counts; p50/p95 |
| L-2 | §7(b) | 20 fixed URLs (`tests/live/urls.txt`) over plain HTTP | ≥ 70% give ≥ 500 characters |
| L-3 | FR-5, §7(c) | JS-only page through the container stack | content via browser |
| L-4 | FR-7, §7(c) | Proxied `browser_navigate` + `browser_snapshot` | snapshot text returned |
| L-5 | FR-10, §7(c) | Proxied `browser_take_screenshot` | OCR text, no image (mode `ocr`) |
| L-6 | FR-8/9, §7(c) | `ocr-image` on the fixture PNG through the OCR container | accuracy bar of T-24 |
| L-7 | NFR-1 | `podman images` | incsact ≤ 30 MB, OCR ≤ 80 MB; binary ≤ 15 MB |
| L-8 | NFR-2 | Time from process start to accepting a TCP connection | ≤ 100 ms |
| L-9 | NFR-3 | `podman stats` after 10 s idle | incsact ≤ 20 MB; whole stack reported |
| L-10 | NFR-5 | `podman inspect` user, read-only, caps, published ports | non-root, read-only, no caps, only 127.0.0.1:8930 |
| L-11 | A9 | From the browser sidecar: reach `ocr:8080`, 169.254.169.254 | OCR unreachable; metadata result recorded |
