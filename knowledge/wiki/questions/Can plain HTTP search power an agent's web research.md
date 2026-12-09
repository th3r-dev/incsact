---
type: question
title: Can plain HTTP search power an agent's web research?
status: developing
created: 2026-12-09
updated: 2026-12-09
tags:
  - incsact
  - search
  - findings
---

# Can plain HTTP search power an agent's web research?

Partly. Measured while building incsact on 2026-12-09, from a Mac on a home connection
(project test evidence in `target/evidence/`, not an independent source).

## Engines

- **Bing** answers plain HTTP with unrelated pages unless the request carries browser navigation
  headers (`Sec-Fetch-*`, `Accept`, `Upgrade-Insecure-Requests`). Even with them, some queries
  return junk (TikTok and YouTube pages for "rust borrow checker lifetimes").
- **DuckDuckGo** `html.duckduckgo.com` worked for some reqwest requests, then returned its 202 bot
  challenge. curl and real headless Chromium got the challenge from the start.
- **Brave** cloaks every result link behind `/go/v1/…` with a script-only redirect, so plain HTTP
  can't recover target URLs. Dropped from the HTTP engines.

## Results

- Fixed set of 30 queries (20 English, 10 Thai): 20/30 answered over plain HTTP on the first run,
  12/30 after about 100 test queries that day. The browser fallback then got the same junk.
- Fixed set of 20 URLs: 18/20 gave at least 500 characters over plain HTTP. Page reading is
  reliable; search is not.
- A relevance gate (at least half the results mention a query term) is what caught the junk.
  Without it the tool would have passed unrelated pages to the agent.

## Decision

Keep HTTP-first with the relevance gate and an honest error. For dependable search, add a
sanctioned backend (Brave Search API or self-hosted SearXNG) as another engine.

Related: SRS assumptions A10, A14 in the incsact repo.
