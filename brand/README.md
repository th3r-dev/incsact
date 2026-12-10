# incsact brand

Reworked on 2026-12-11 from references in the Inspo archive. I took a dark background with one
bright accent and monospace tool names from tinybird.co and unkey.com, a teal paired with a warm
yellow from rust-lang.org, and a logo drawn in single lines from ollama.com. Nothing is copied 1:1,
and the reference images stay out of this repo.

## Files

| File | What it is |
|---|---|
| `logo.svg` | Mark: a magnifier drawn in lines. Inside the lens, a line of text ends in an amber dot (the result it found). Teal and amber, for dark backgrounds. |
| `logo-app.svg` | The mark on an ink rounded square, for app and plugin listings that may have a white background. Copied to `plugin/assets/logo.svg`. |
| `logo-mono.svg` | The same mark in one color (`currentColor`), for favicons, print and light backgrounds. |
| `tokens.json` | Palette, color roles and fonts. |
| `lens.py` | Builds the banner SVG. The copy, colors and geometry are all in this file. |
| `lens-1280x640.svg` | Rendered banner, text kept as text and fonts embedded. |
| `lens-1280x640.png` | The 1x PNG to upload as the GitHub social preview. |
| `lens-1280x640@2x.png` | 2x. |
| `lens-1280x640-400.png`, `-crop.png` | Check previews: phone width and the 1.91:1 link crop. |

## Palette

| Token | Hex | Use | On ink |
|---|---|---|---|
| ink | `#0E1416` | background | |
| panel | `#16201F` | brand panel | |
| text | `#E6EFEC` | headings | 15.86:1 |
| text-2 | `#A9BDB8` | step lines | 9.43:1 |
| text-3 | `#86A09A` | step numbers | 6.64:1 |
| teal | `#2DD4BF` | the mark, the lens, one word of the headline | 9.98:1 |
| amber | `#F5B841` | only one thing per surface: the dot in the mark and the CTA | ink text on amber 10.45:1 |

Fonts: Archivo (800 for display, 500 for text) and JetBrains Mono 500.

## Banner

The banner takes its layout from eight real Open Graph images in the same category, collected on
2026-12-11: firecrawl.dev, jina.ai/reader, exa.ai, browserbase.com, tavily.com, ollama.com, bun.sh
and deno.com. The mark is blown up into the picture and cropped by the edge (Ollama, Browserbase).
The headline has one accent word (Firecrawl, Bun), and the copy is 13 words, which is about what
those banners carry. Raw HTML sits outside the lens, and inside it the same page comes out as
clean markdown. That is what incsact does. The reference images stay out of this repo.

The earlier `rail-night` banner was the banner skill's four-step template in this palette. It
listed tool names and ran to about 50 words, so this one replaces it.

## Bench

```
lens-1280x640.svg: 1280x640, 1 core boxes, 3 texts
  worst contrast 15.86:1 ('incsact')
  smallest core text at 400px wide: 18.1px
  PNG 1x: 151 KB
bench: pass
```

Six rounds of review by a fresh critic, scored against the references: 6.8, 6.8, 6.5, 7.2, 7.2,
7.0. The bar is 8. The slop tells cleared by round 2. What is left is spacing between the
headline and the lens, and the HTML texture, which turns to mush at 400px.

## Rebuild

```
F=~/.claude/plugins/cache/th3-skills/th3-skills/4.1.0/skills/shipped/design/core/examples/github-profile/src/fonts
S=~/.claude/plugins/cache/th3-skills/th3-skills/4.1.0/skills/shipped/design/banner-design/scripts
uv run brand/lens.py --fonts $F
uv run $S/bench.py brand/lens-1280x640.svg --margin 64
```
