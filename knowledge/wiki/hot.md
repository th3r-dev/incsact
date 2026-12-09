---
type: meta
title: Hot Cache
status: developing
created: 2026-12-09
updated: 2026-12-09
tags:
  - meta
  - hot-cache
---

# Recent Context

Navigation: [[index|Wiki index]] · [[overview|Vault overview]] · [[log|Operation history]]

## Last Updated

2026-12-09: incsact MVP built (issue #1, branch `feat/1-incsact-mvp`).

## Key Recent Facts

- incsact: Rust MCP (rmcp 3.12.1) with search, page reading, a playwright-mcp browser sidecar and a Tesseract OCR worker (eng + tha), run with podman compose.
- Budgets met: 11.3 MB image, 9 ms startup, about 2 MB idle RAM, OCR image 69.2 MB.
- Search over plain HTTP missed its 70% bar (20/30, then 12/30); pages hit 18/20. See [[questions/Can plain HTTP search power an agent's web research|the search findings]].

## Recent Changes

- Saved the plain HTTP search findings.

## Active Threads

- Decide on a sanctioned search backend (Brave Search API or SearXNG).
