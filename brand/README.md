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
| `incsact.banner.json` | Banner spec (copy, colors, layout), the source of the images below. |
| `rail-night-1280x640.svg` | Rendered banner, text kept as text and fonts embedded. |
| `rail-night-1280x640.png` | The 1x PNG to upload as the GitHub social preview. |
| `rail-night-1280x640@2x.png` | 2x. |
| `rail-night-1280x640-400.png`, `-crop.png` | Check previews: phone width and the 1.91:1 link crop. |

## Palette

| Token | Hex | Use | On ink |
|---|---|---|---|
| ink | `#0E1416` | background | |
| panel | `#16201F` | brand panel | |
| text | `#E6EFEC` | headings | 15.86:1 |
| text-2 | `#A9BDB8` | step lines | 9.43:1 |
| text-3 | `#86A09A` | step numbers | 6.64:1 |
| teal | `#2DD4BF` | the mark, the rail, the edge stripe | 9.98:1 |
| amber | `#F5B841` | only one thing per surface: the dot in the mark and the CTA | ink text on amber 10.45:1 |

Fonts: Archivo (800 for display, 500 for text) and JetBrains Mono 500.

## Bench

```
rail-night-1280x640.svg: 1280x640, 2 core boxes, 24 texts
  worst contrast 6.64:1 ('01')
  smallest core text at 400px wide: 10.0px
  PNG 1x: 76 KB
bench: pass
```

I also built two other versions: a light background with four columns, and a dark 2x2 tile grid.
I dropped both. In the columns version the long tool names broke over two lines and left empty
space, and the grid version looked like a dashboard instead of a list of steps. I checked
grayscale and spelling by eye.

## Rebuild

```
S=~/.claude/plugins/cache/th3-skills/th3-skills/4.1.0/skills/shipped/design/banner-design/scripts
uv run $S/banner.py brand/incsact.banner.json
uv run $S/bench.py brand/rail-night-1280x640.svg
```
