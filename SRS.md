# SRS: incsact

## 0. Glossary
- **MCP**: Model Context Protocol, how an AI agent calls tools on a server.
- **Sidecar**: a second container next to incsact; here the playwright-mcp browser.
- **OCR worker**: the same incsact binary run as `--ocr-worker` in its own container with Tesseract.
- **Streamable HTTP**: MCP's HTTP transport (one `/mcp` endpoint).
- **Skill**: a `SKILL.md` an agent reads to learn when and how to use these tools.
- **Private / non-public address**: loopback, RFC 1918, link-local (incl. the cloud metadata IP
  169.254.169.254), CGNAT 100.64/10, IPv6 unique-local, multicast, unspecified, documentation ranges.
- **DNS rebinding**: a hostname that resolves public at check time and private at connect time.
- **Yields nothing** (FR-1/2): HTTP error or non-2xx, zero parsed results, or a result set that
  fails the relevance check (FR-1).

## 1. Purpose
Can one small Rust binary (official `rmcp` SDK) give an AI agent the full research loop that
`mrkrsl/web-search-mcp` gives (search, read pages), plus a real browser (`microsoft/playwright-mcp`)
and OCR, while staying far lighter and faster than the Node + Playwright original? The uncertainty is
whether plain HTTP plus Rust parsing handles most searches and pages, with the browser and OCR as
fallbacks behind one MCP endpoint, in containers, without opening the host network to the agent.

## 2. Scope
- **In scope:** the three web-search-mcp tools (same names and params), an `ocr-image` tool,
  proxied `browser_*` tools from a playwright-mcp sidecar, browser fallback for search and fetch,
  OCR of image URLs and browser screenshots, a URL guard, streamable HTTP and stdio transports,
  a podman compose stack, an agent research skill, branding, and a test suite.
- **Out of scope:** relevance scoring and the multi-engine "best of" mode; Firefox/WebKit; OCR of
  images embedded in articles, PDFs and table layout; auth on the HTTP endpoint (bound to loopback);
  result caching; a hosted deployment.

## 3. Background / Prior Art
- web-search-mcp: Bing > Brave > DuckDuckGo, browser first for search, axios first for content,
  browser fallback; 3 tools; env knobs for timeouts and content length.
- rmcp 3.12.1: `#[tool_router]`/`#[tool]` macros, `StreamableHttpService` on axum, `stdio()`,
  and a streamable-HTTP client, so one crate does both the server and the playwright client.
- playwright-mcp: Docker image (headless Chromium only), HTTP on `--port`, Host-header allowlist
  (`--allowed-hosts`), `--isolated` profile; its README says it is not a security boundary.
- Known failure modes: engines block or change HTML (fail soft, next engine); SSRF through a fetch
  tool (guard at DNS/connect time so redirects and DNS rebinding are covered); decompression bombs
  for OCR (pixel cap); prompt injection inside fetched text (the skill treats it as data).
- Tesseract (`eng`, `tha`) on Alpine is the standard small OCR runtime; the CLI is enough.

## 4. Functional Requirements
- **FR-1** `get-web-search-summaries {query, limit=5 (1-10)}` shall return up to `limit` results
  `{title, url, description}` from the first engine (Bing, then DuckDuckGo, over HTTP) whose result
  set is relevant, naming the engine used. Relevant = at least half the parsed results contain a
  query term (case-insensitive, in title or description; terms of ≥ 2 characters, substring match so
  Thai works). Engine redirect links are unwrapped to the target URL.
- **FR-2** When every HTTP engine yields nothing and a browser is configured, search shall retry
  through the browser and return its results; with no browser it shall return a tool error
  naming every engine that failed.
- **FR-3** `full-web-search {query, limit=5, includeContent=true, maxContentLength}` shall return
  FR-1 results, each with the extracted page text fetched concurrently (per-page timeout); a page
  that fails carries an `error` field instead of failing the whole call. Every page result carries
  provenance: `finalUrl`, `status`, `fetchedVia` (`http`|`browser`|`ocr`).
- **FR-4** `get-single-web-page-content {url, maxContentLength}` shall return title and main text
  (no script/style/nav/header/footer/aside), truncated to `maxContentLength` characters.
- **FR-5** When a page's extracted text is shorter than 200 characters or the status is 403/429/503
  and a browser is configured, FR-4 shall retry through the browser.
- **FR-6** URL guard: any URL fetched by incsact, sent to the browser fallback, or passed to the
  proxied `browser_navigate` shall be refused unless it is http(s) and every resolved address is
  public (not loopback, private, link-local, CGNAT, unique-local, multicast, unspecified,
  documentation or metadata). The check runs in the DNS resolver used at connect time, so it holds
  after every redirect (≤ 5) and against DNS rebinding. Bodies are capped at 5 MB. The resolver's
  inner lookup is injectable so tests can map a public-looking name to a private IP and see it refused.
- **FR-7** With a browser configured, `tools/list` shall include the upstream `browser_*` tools,
  and calling one shall forward the call and return the upstream result. The merge is a hand-written
  `ServerHandler::list_tools`/`call_tool` over the static `#[tool_router]` tools (time-box 2 h). With
  the browser unreachable, `tools/list` shall still list the local tools.
- **FR-8** `ocr-image {url | base64, lang="eng+tha"}` shall return the recognised text and mean
  confidence. On the fixture image (known English + Thai lines) at least 90% of English words and
  every Thai keyword shall be recovered. It refuses inputs over 10 MB, over 40 megapixels, or not PNG/JPEG/WebP/GIF/BMP/TIFF,
  and returns a clear error when OCR is not configured.
- **FR-9** FR-4 and FR-3 shall OCR a URL whose content-type is `image/*` instead of extracting HTML.
- **FR-10** Image blocks in proxied `browser_*` results shall be replaced by their OCR text
  (`INCSACT_IMAGE_MODE=ocr`, default) or kept alongside it (`both`).
- **FR-11** `incsact` serves MCP over streamable HTTP at `/mcp` (default `127.0.0.1:8930`) and
  over stdio with `--stdio`; `incsact --ocr-worker` serves `POST /ocr`.
- **FR-13** (issue #3) When `INCSACT_SEARXNG_URL` is set, search shall try the self-hosted SearXNG
  JSON API first, with the same relevance gate, and fall back to the scraped engines when it fails.
- **FR-12** `incsact --selftest` runs the offline checks (guard, extract, parsers) and exits with
  the number of failures, capped at 255.

## 5. Non-Functional Requirements
- Budgets are absolute (no measured baseline for web-search-mcp; its stated runtime is Node ≥ 18
  plus Playwright Chromium and Firefox).
- **NFR-1** Release binary ≤ 15 MB; incsact runtime image ≤ 30 MB; OCR image ≤ 80 MB.
- **NFR-2** Process ready to accept connections ≤ 100 ms after start (measured locally).
- **NFR-3** Idle RSS of the incsact container ≤ 20 MB; whole-stack idle RSS (incsact + browser + OCR)
  measured and reported.
- **NFR-4** Over the fixed live query set (§7), summaries latency p50/p95, the per-engine success
  count and the HTTP-only vs browser-fallback split are measured and reported.
- **NFR-5** Containers run as non-root with a read-only rootfs (tmpfs `/tmp` where tools need it,
  e.g. Tesseract) and all capabilities dropped; only incsact's port is published, on host loopback.
  The OCR worker sits on an internal-only network the browser can't reach.

## 6. Assumptions
- A1 Engine order follows web-search-mcp, but all engines go over HTTP first because that's the
  fast path; the browser is the fallback (the original went browser first for search).
- A2 OCR languages are `eng+tha`, because the user writes in Thai and English.
- A3 The HTTP endpoint has no auth: it binds to loopback in compose. Exposing it needs auth first.
- A4 OCR worker = same binary in `--ocr-worker` mode on Alpine + tesseract CLI, so there's one codebase.
- A5 `allow_private` exists only as an in-process config field for tests; no env/CLI switch.
- A6 Defaults: timeout 10 s per request, `maxContentLength` 20 000 characters (the original's
  500 000 floods an agent's context), 30 s per OCR image.
- A8 (Contrarian, Executor) Guard rejection is tested through an injected resolver, not through
  `allow_private`; `allow_private` only lets in-process fixture sites serve happy paths.
- A9 (Contrarian, accepted in part) The browser sidecar's own subrequests, redirects and iframes are
  not covered by FR-6. Mitigation: OCR worker on a separate internal network; egress from the sidecar
  is probed and reported in e2e. A full egress firewall is out of scope (host-firewall work).
- A10 (peer review) Scraping Bing/Brave/DuckDuckGo HTML may conflict with their terms and breaks when
  markup changes. incsact sends one request per tool call, no bulk crawling; fixture tests catch
  parser drift and the live set measures it. Sanctioned APIs (Brave Search API, SearXNG) are the
  documented upgrade path.
- A11 (Expansionist, rejected) Auth middleware seam, engine trait and multi-upstream proxy: out of
  scope per §2. Provenance fields (FR-3) accepted because adding them later would break callers.
- A12 (First Principles, accepted as build order) Build FR-1/4/5 and run the live set first, then
  the proxy and OCR (FR-7 to FR-10). The full scope stays because the user asked for it.
- A13 Live tests run from the developer's Mac (residential egress through the podman VM); results
  depend on that network and are reported as such.
- A14 (research, 2026-12-09) Brave is dropped from the HTTP engines: its HTML cloaks every result
  link behind `/go/v1/…` with a script-only redirect, so plain HTTP can't recover the target URL.
  Bing answers plain HTTP with junk unless the request carries browser navigation headers
  (`Sec-Fetch-*`, `Accept`), so incsact sends them. DuckDuckGo's HTML endpoint returned its 202
  bot challenge from this network even to real Chromium, so its parser fixture is synthetic
  (built from the documented `result__a`/`uddg=` markup) and the live set will show its real rate.
- A15 (build, 2026-12-09) The OCR client first sent `lang=eng+tha` unescaped; `+` decodes as a space
  in a query string, so the worker refused every request. The fake worker in the tests didn't check
  `lang`, so only the container e2e run caught it. Fixed, and the fake now checks `lang`.
- A16 (build) The browser fallback now gives up after 20 s; playwright-mcp's own navigation timeout
  is 60 s, which pushed search p95 to 61 s.
- A17 (build) English OCR uses the 4 MB `tessdata_fast` model instead of Alpine's 22 MB standard
  model, to meet the 80 MB OCR image budget; the accuracy bar still passes.
- A18 (issue #3) SearXNG runs as an internal compose service with a per-start random secret, its
  limiter off (only incsact talks to it) and a read-only settings file. It scrapes engines too, but
  spreads queries over many (Google CSE, Brave, Startpage, Wikipedia, …), which is what made it
  hold up where Bing and DuckDuckGo alone failed.
- A7 Only Chromium (playwright-mcp's Docker image supports headless Chromium only).

## 7. Success Criteria
Proven when all hold:
(a) every test in `TEST_PLAN.md` passes in `cargo test` (fixture-driven; no live network);
(b) live set: of the 30 fixed queries in `tests/live/queries.txt` (20 English, 10 Thai), at least
70% get a relevant FR-1 result over plain HTTP; of the 20 fixed URLs in `tests/live/urls.txt`, at
least 70% yield ≥ 500 characters of text over plain HTTP; per-engine counts are reported;
(c) the containerised e2e run returns results for a browser-fallback page, a proxied browser call
and an OCR'd image;
(d) NFR-1/2/3/5 hold as measured.
Disproven if (b) falls below 70% for search: then the browser is the main path and "lightweight"
needs rethinking. Also disproven if NFR-1/3 miss by more than 2×.

## 8. Council Review
- **Agrees:** §7 couldn't fail as written. "Real results" from a handful of queries proves nothing,
  and FR-1's "≥ 1 result" passes on consent or CAPTCHA pages (Contrarian, First Principles, peer
  review 4/4). Confirmed in research: Bing's HTML for "rust programming language" returned ten
  Google sign-in pages.
- **Clashes:** First Principles wanted to cut the PoC to FR-1/4/5 with no MCP; the Expansionist
  wanted a gateway platform. The spec keeps the user's full scope, adopts the gate as build order
  (A12), and rejects the platform seams (A11).
- **Blind spots (peer review):** the terms-of-service and selector-drift cost of scraping (A10); no
  one checked for a sanctioned API path (documented as the upgrade path).
- **Verdict:** relevance-gated FR-1, a fixed 30-query/20-URL live set with a 70% bar in §7, an
  injectable-resolver guard seam, OCR accuracy bar, provenance fields, and a glossary.
- **First move:** `src/guard.rs` with the injectable resolver and its tests.
