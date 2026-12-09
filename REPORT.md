# incsact MVP report

> **Update (issue #3):** with a bundled SearXNG as the first engine, the same 30-query live set
> reached 30/30 without the browser (p50 439 ms, p95 1.6 s), so §7(b) now passes for search too.
> The rest of this report describes the MVP as first built (PR #2).

Issue #1. Built and measured on 2026-12-09 on a Mac (podman 5, arm64) on a home connection.

## Answer to the PoC question

A small Rust binary on rmcp does the job for everything except search. Page reading, the browser
proxy, OCR and the footprint all meet their bars: an 11.3 MB image that is ready in 8 ms and idles
at about 2 MB. Search over plain HTTP missed its bar (66%, then 40% once the engines had flagged the
network), and the browser fallback didn't recover it. By the SRS §7 disproof rule, free scraping of
Bing and DuckDuckGo can't be the main search path. A sanctioned backend (Brave Search API or
self-hosted SearXNG) is the next step.

## Requirements

| Req | Result | Evidence |
|---|---|---|
| FR-1 summaries, relevance gate | Pass | T-1 to T-7; live: the gate rejected Bing's junk answers |
| FR-2 browser search fallback | Pass (offline), no help live | T-9; live run: the browser got the same junk |
| FR-3 full search, partial failures, provenance | Pass | T-10, T-11 |
| FR-4 page text | Pass | T-4, T-12, T-13; live 18/20 URLs |
| FR-5 browser for thin/blocked pages | Pass | T-14, T-15; L-3 (quotes.toscrape.com/js) |
| FR-6 URL guard | Pass | T-6, T-16 to T-21; L-4d |
| FR-7 proxied browser tools | Pass | T-21 to T-23; L-4 (29 tools) |
| FR-8 `ocr-image` | Pass | T-24 to T-27; L-6: 15/15 words, all Thai keywords, confidence 93 |
| FR-9 image URLs OCR'd | Pass | T-28 |
| FR-10 screenshots to text | Pass | T-29, T-30; L-5 |
| FR-11 HTTP and stdio | Pass | T-31, T-32; stdio checked by hand (29 tools via `podman run -i`) |
| FR-12 `--selftest` | Pass | T-33; also in the container |
| NFR-1 sizes | Pass | binary 11.1 MB, image 11.3 MB, OCR image 69.2 MB |
| NFR-2 startup | Pass | 8 ms |
| NFR-3 idle RAM | Pass | incsact 2 MB; stack: browser 255 to 600 MB, OCR under 1 MB |
| NFR-4 latency and split | Reported | first run: p50 372 ms, p95 1046 ms; 13 Bing, 7 DuckDuckGo, 10 failed |
| NFR-5 hardening | Pass | L-10, L-11 |
| §7(b) search ≥ 70% over HTTP | **Fail** | 20/30, then 12/30 |
| §7(b) pages ≥ 70% over HTTP | Pass | 18/20 |

Gates: `cargo test` 34 passed, `cargo clippy -D warnings` clean, `cargo fmt --check` clean,
`scripts/e2e.sh` 15/15, Containerfile audit with no HIGH findings.

## Found during the build

- Brave cloaks every result URL, so it can't be used over plain HTTP (A14).
- Bing needs browser navigation headers, and still serves unrelated pages to automated clients (A14).
- The OCR client sent `eng+tha` unescaped, so every OCR request failed in the real stack. The fake
  worker didn't check `lang`, so only the container run caught it. Fixed, and the test now checks it (A15).
- A slow browser fallback held calls for 60 s; it's capped at 20 s now (A16).

## Assumptions to confirm (SRS §6)

- A3: no auth on the endpoint, so it must stay on loopback.
- A9: the browser's own requests and in-page JavaScript aren't guarded; only network separation limits them.
- A10: scraping engines may conflict with their terms.
- A2/A17: OCR is English + Thai only, with the fast English model.

## Not proven, and what a full build needs

- Dependable search: add a Brave Search API or SearXNG engine and re-run the live set.
- Auth on the MCP endpoint before any non-loopback use.
- An egress firewall for the browser sidecar.
- OCR for images inside articles and for PDFs.
- No amd64 run yet; the images are pinned by multi-arch digest but were only built on arm64.
