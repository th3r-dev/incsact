# incsact brand

incsact had no brand before this. The palette, mark and fonts here were set together with the
banner, so change them freely.

## Files

| File | What it is |
|---|---|
| `logo.svg` | Mark: a magnifier with two text lines in the lens (search, then read). Teal badge, dark glyph. |
| `logo-mono.svg` | Same glyph in one color (`currentColor`), for 32 px favicons, print and dark or light grounds. |
| `tokens.json` | Palette, contrast-checked pairs, fonts. |
| `incsact.banner.json` | Banner spec: copy, colors, layout. The source of the images below. |
| `columns-incsact-1280x640.svg` | Rendered banner (live text, fonts embedded). |
| `columns-incsact-1280x640.png` | 1x, upload as the GitHub social preview. |
| `columns-incsact-1280x640@2x.png` | 2x. |
| `columns-incsact-1280x640-400.png`, `-crop.png` | Bench previews: phone width and the 1.91:1 link crop. |

No separate wordmark: the name is set in Archivo 800 by the banner.

## Palette

| Token | Hex | Use |
|---|---|---|
| background | `#E8F1EE` | steps area |
| foreground | `#0B1A1A` | headings, panel |
| foreground-2 | `#24403D` | step lines |
| foreground-3 | `#3A5753` | step numbers |
| accent | `#2DD4BF` | mark badge, edge stripe |
| accent-bright | `#5EEAD4` | text on the dark panel (CTA) |

Pairs: foreground on background 15.5, foreground-2 9.73, foreground-3 6.84, on-panel on panel 15.5,
accent-bright on panel 12.06, panel on accent 9.59 (all :1).
Fonts: Archivo (800 display, 500 text) and JetBrains Mono 500, the two the banner toolkit embeds.

## Bench

`uv run <skill>/banner-design/scripts/bench.py columns-incsact-1280x640.svg`, exit code 0:

```
columns-incsact-1280x640.svg: 1280x640, 2 core boxes, 29 texts
  worst contrast 6.84:1 ('01')
  smallest core text at 400px wide: 10.0px
  PNG 1x: 61 KB
bench: pass
```

| Check | Result |
|---|---|
| safe zone (core boxes 64 px from edges) | pass |
| contrast >= 4.5:1 | pass (worst 6.84:1) |
| type size (core >= 10 px at 400 px wide) | pass (10.0 px) |
| file size < 1 MB | pass (61 KB) |

Grayscale and spelling were checked by eye.

## Rebuild

```
S=~/.claude/plugins/cache/th3-skills/th3-skills/4.1.0/skills/shipped/design/banner-design/scripts
uv run $S/banner.py brand/incsact.banner.json
uv run $S/bench.py brand/columns-incsact-1280x640.svg
```
