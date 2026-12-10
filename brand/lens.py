# /// script
# requires-python = ">=3.10"
# dependencies = ["fonttools==4.65.0", "brotli==1.2.1"]
# ///
"""Render brand/lens-1280x640.svg, the GitHub social preview.

Run: uv run brand/lens.py --fonts <dir with arc-500/800.woff2 and jbm-500.woff2>
     (th3-skills ships them in skills/shipped/design/core/examples/github-profile/src/fonts)
"""
import argparse, base64, io, pathlib
from html import escape
from fontTools.ttLib import TTFont
from fontTools import subset

W, H = 1280, 640
INK, PANEL, TEXT, TEXT2 = "#0E1416", "#16201F", "#E6EFEC", "#A9BDB8"
TEAL, AMBER, RAW = "#2DD4BF", "#F5B841", "#273534"
CX, CY, R = 1000, 320, 212

RAW_HTML = [
    '<div class="nav"><ul><li><a href="/">',
    '<script>window.dataLayer=[];gtag(',
    '<span class="ad-slot" data-id="7">',
    '<div id="cookie"><button>Accept',
    '<p class="lead">The Rust SDK for',
    '<footer><a href="/privacy">Privacy',
    '<iframe src="//ads.example/x">',
    '<div class="sidebar"><h4>Related',
    '<script async src="/bundle.js">',
    '<nav aria-label="breadcrumb"><ol>',
    '<div class="modal"><h2>Subscribe',
    '<link rel="stylesheet" href="/a.css">',
    '<section><h1>Rust MCP SDK</h1>',
    '<p>Typed tools, stdio and HTTP',
]

PAGE = [
    ("# Rust", TEXT),
    ("MCP SDK", TEXT),
]


def face(fonts, fam, key, weight, text):
    f = TTFont(fonts / f"{key}-{weight}.woff2")
    s = subset.Subsetter()
    s.populate(text=text + " ")
    s.subset(f)
    f.flavor = "woff2"
    b = io.BytesIO()
    f.save(b)
    data = base64.b64encode(b.getvalue()).decode()
    return f"@font-face{{font-family:{fam};font-weight:{weight};src:url(data:font/woff2;base64,{data}) format('woff2')}}"


def raw_web():
    rows = []
    for i in range(30):
        line = RAW_HTML[i % len(RAW_HTML)] + RAW_HTML[(i * 5 + 3) % len(RAW_HTML)]
        rows.append(f'<text x="{720 + (i * 37) % 40}" y="{18 + i * 22}" font-family="M" font-weight="500" font-size="18" fill="{RAW}">{escape(line)}</text>')
    return "".join(rows)


def mark(x, y, k):
    return (f'<g transform="translate({x} {y}) scale({k})"><circle cx="26" cy="26" r="17" fill="none" stroke="{TEAL}" stroke-width="5"/>'
            f'<path d="M39 39L55 55" stroke="{TEAL}" stroke-width="7" stroke-linecap="round"/>'
            f'<path d="M17 26H28" stroke="{TEXT}" stroke-width="4" stroke-linecap="round"/>'
            f'<circle cx="34.5" cy="26" r="3.5" fill="{AMBER}"/></g>')


def build(fonts):
    x0, y0, step = CX - 132, CY - 12, 72
    lines = [f'<text x="{x0}" y="{y0 + i * step}" font-family="M" font-weight="800" font-size="60" fill="{fill}">{escape(s)}</text>'
             for i, (s, fill) in enumerate(PAGE)]
    head = (
        mark(70, 186, 1.3)
        + f'<text x="160" y="246" font-family="A" font-weight="800" font-size="58" letter-spacing="-1" fill="{TEXT}">incsact</text>'
        + f'<text x="72" y="370" font-family="A" font-weight="800" font-size="86" letter-spacing="0" fill="{TEXT}">The web, <tspan fill="{TEAL}">read</tspan></text>'
        + f'<text x="72" y="462" font-family="A" font-weight="800" font-size="86" letter-spacing="0" fill="{TEXT}">for your agent.</text>'
    )
    a_text = "incsactThe web, readfor your agent."
    m500 = "".join(RAW_HTML)
    m800 = "".join(s for s, _ in PAGE)
    css = face(fonts, "A", "arc", 800, a_text) + face(fonts, "M", "jbm", 500, m500) + face(fonts, "M", "jbm", 800, m800)
    hx, hy = CX + (R - 20) * 0.7071, CY + (R - 20) * 0.7071
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}" role="img">'
        '<title>incsact: the web, read for your agent. Raw HTML in, clean text out.</title>'
        f'<style>{css}</style>'
        f'<defs><linearGradient id="fade" x1="720" x2="900" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#fff"/></linearGradient><mask id="raw"><rect width="{W}" height="{H}" fill="url(#fade)"/></mask><clipPath id="lens"><circle cx="{CX}" cy="{CY}" r="{R - 14}"/></clipPath></defs>'
        f'<rect width="{W}" height="{H}" fill="{INK}" data-bg="{INK}"/>'
        f'<g data-zone="decor" data-bg="{INK}" aria-hidden="true" mask="url(#raw)">{raw_web()}</g>'
        f'<path d="M{hx:.0f} {hy:.0f}L{W + 60} {H + 160}" stroke="{TEAL}" stroke-width="60" stroke-linecap="round"/>'
        f'<circle cx="{CX}" cy="{CY}" r="{R}" fill="{PANEL}" stroke="{TEAL}" stroke-width="30"/>'
        f'<g clip-path="url(#lens)" data-zone="decor" data-bg="{PANEL}">{"".join(lines)}</g>'
        f'<g data-zone="core" data-bg="{INK}">{head}</g>'
        '</svg>'
    )


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--fonts", required=True, type=pathlib.Path)
    a = p.parse_args()
    out = pathlib.Path(__file__).with_name("lens-1280x640.svg")
    out.write_text(build(a.fonts))
    print(out)


if __name__ == "__main__":
    main()
