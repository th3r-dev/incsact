# incsact

![incsact: search, read, browse and cite the web from an AI agent](brand/columns-incsact-1280x640.png)

incsact is an MCP server that gives AI agents web research tools: search, page reading, a real
browser for JavaScript pages, and OCR so screenshots and images come back as text. It is a Rust
port of [mrkrsl/web-search-mcp](https://github.com/mrkrsl/web-search-mcp) built on the official
[Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk), with
[microsoft/playwright-mcp](https://github.com/microsoft/playwright-mcp) as the browser.

The server image is 11 MB, starts in about 9 ms and idles at a few MB of RAM. Search goes
through a bundled, self-hosted [SearXNG](https://github.com/searxng/searxng). The browser, SearXNG
and the OCR worker run beside it in the same compose stack.

## Quick start

Needs podman (or docker) with compose.

```sh
podman compose up -d --build
claude mcp add --transport http incsact http://127.0.0.1:8930/mcp
```

The repo also ships `.mcp.json`, so Claude Code opened in this folder finds the server without the
second command. Stop the stack with `podman compose down`.

To let the client start incsact per session over stdio instead (the SearXNG, browser and OCR
containers still need to be up for those features):

```sh
podman run -i --rm --network incsact_web --network incsact_ocr \
  -e INCSACT_SEARXNG_URL=http://searxng:8080 \
  -e INCSACT_BROWSER_URL=http://playwright:8931/mcp -e INCSACT_OCR_URL=http://ocr:8080 \
  localhost/incsact:latest --stdio
```

## Tools

| Tool | What it does |
|---|---|
| `get-web-search-summaries {query, limit}` | Titles, URLs and snippets. Asks the bundled SearXNG first, then Bing and DuckDuckGo over plain HTTP, then the same engines in the browser. |
| `full-web-search {query, limit, includeContent, maxContentLength}` | The same search plus each result's page text, fetched in parallel. A page that fails gets an `error` field; the rest still return. |
| `get-single-web-page-content {url, maxContentLength}` | Main text of one page, without navigation, scripts or footers. Uses the browser when plain HTTP gets a thin or blocked page, and OCR when the URL is an image. |
| `ocr-image {url \| base64, lang}` | Text in an image, English and Thai (`eng`, `tha`, `eng+tha`). |
| `browser_*` | Every playwright-mcp tool (navigate, snapshot, click, type, screenshot, …), passed through. Screenshots come back as OCR text unless `INCSACT_IMAGE_MODE=both`. |

The first three keep web-search-mcp's names and parameters, so clients written for it work
unchanged. Results also carry `finalUrl`, `status` and `fetchedVia` (`http`, `browser` or `ocr`).

[`plugin/skills/incsact-research/SKILL.md`](plugin/skills/incsact-research/SKILL.md) teaches an
agent how to use these tools well: search first, read two to four primary sources, escalate to the
browser only when a page needs it, and cite every claim.

## Install as a plugin

The repo is a plugin marketplace for Claude Code, Codex and Antigravity. The plugin in `plugin/`
adds the research skill and registers the MCP server at `http://127.0.0.1:8930/mcp`. It doesn't
start the server, so run `podman compose up -d` first.

| Agent | Install |
|---|---|
| Claude Code | `claude plugin marketplace add th3r-dev/incsact`, then `claude plugin install incsact@incsact` |
| Codex | `codex plugin marketplace add th3r-dev/incsact`, then `codex plugin add incsact@incsact` |
| Antigravity | `agy plugin install ./plugin` from a clone of this repo |

For a local clone, pass its path instead of `th3r-dev/incsact`. Antigravity only lists marketplace
plugins that come from a release `.zip` with a sha256, so until there is a release it installs from
the folder. The repo is private, so the GitHub forms need access to it.

To add only the skill without the plugin:

```sh
ln -s "$PWD/plugin/skills/incsact-research" ~/.claude/skills/incsact-research
```

## Configuration

| Variable | Default | Meaning |
|---|---|---|
| `INCSACT_SEARXNG_URL` | unset (scraped engines only) | SearXNG base URL, e.g. `http://searxng:8080` |
| `INCSACT_BROWSER_URL` | unset (no browser) | playwright-mcp endpoint, e.g. `http://playwright:8931/mcp` |
| `INCSACT_OCR_URL` | unset (no OCR) | OCR worker, e.g. `http://ocr:8080` |
| `INCSACT_IMAGE_MODE` | `ocr` | `ocr` replaces browser images with their text; `both` keeps the image too |
| `INCSACT_TIMEOUT_MS` | `10000` | per-request timeout for page fetches |
| `INCSACT_MAX_CONTENT` | `20000` | default characters of text per page |
| `INCSACT_HOST`, `INCSACT_PORT` | `127.0.0.1`, `8930` | listen address (the image sets `0.0.0.0`; compose publishes on host loopback only) |

`incsact --help` lists the flags: `--stdio`, `--port`, `--ocr-worker` and `--selftest`.

## Security

- **URL guard.** incsact only fetches public internet addresses. The check runs in the DNS
  resolver at connect time, so it also holds for every redirect and against DNS rebinding.
  Loopback, private ranges, link-local (including the cloud metadata address 169.254.169.254),
  CGNAT, IPv6 unique-local and similar ranges are refused, as are IP tricks like
  `http://2130706433/`. Bodies stop at 5 MB.
- **Browser.** URLs passed to `browser_navigate` and to the fallback go through the same check
  first. The browser's own sub-requests, redirects and in-page JavaScript (`browser_evaluate`) are
  not checked, and playwright-mcp says it is not a security boundary. The compose file limits the
  damage: the OCR worker sits on an internal network the browser can't reach, and nothing but
  incsact is published, on 127.0.0.1.
- **OCR inputs** are limited to 10 MB, 40 megapixels and known image formats, checked before
  Tesseract runs, with a 30-second limit per image and one Tesseract process per CPU.
- **Containers.** incsact and the OCR worker run as uid 10001 with a read-only root filesystem;
  the browser runs as its image's non-root `node` user. All three drop every capability and set
  `no-new-privileges`. Base images are pinned by multi-arch digest.
- **No auth** on the MCP endpoint. That is fine on 127.0.0.1; put auth in front before exposing
  it anywhere else.

## Testing

```sh
cargo test                 # 36 offline tests: guard, extractor, parsers, OCR, MCP end to end
cargo clippy --all-targets -- -D warnings
incsact --selftest         # offline checks inside any build, exit code = failures
scripts/e2e.sh             # container stack: browser, proxy, OCR accuracy, size/RAM/startup budgets
scripts/e2e.sh --live      # also the fixed live set of 30 queries and 20 URLs
```

The tests map to `TEST_PLAN.md`, which maps to the requirements in `SRS.md`. The e2e script writes
its evidence to `target/evidence/`.

## Measured results

From the build on 2026-12-09, on a Mac (podman, arm64) with a home internet connection:

| Check | Budget | Result |
|---|---|---|
| Server binary / image | 15 MB / 30 MB | 11.1 MB / 11.3 MB |
| OCR image | 80 MB | 69.2 MB |
| Ready to accept connections | 100 ms | 9 ms |
| Idle RAM (incsact) | 20 MB | about 2 MB |
| Pages read over plain HTTP (20 fixed URLs) | 70% | 18/20 (90%) |
| OCR on the English + Thai test image | 90% of words, all Thai keywords | 15/15 words, all keywords, confidence 93 |
| Searches answered without the browser (30 fixed queries) | 70% | 30/30 through SearXNG, p50 439 ms, p95 1.6 s |

Scraping Bing and DuckDuckGo directly was not enough. Bing answers automated requests with
unrelated pages (TikTok and YouTube links for "rust borrow checker lifetimes"), and DuckDuckGo
returns a bot challenge after a few dozen requests. Without SearXNG the same 30 queries got 20/30,
then 12/30 once the network was flagged. incsact rejects result sets that don't mention the query,
so junk never reaches the agent, and it keeps Bing and DuckDuckGo as fallbacks when SearXNG is down.

## License

Not chosen yet.
