//! HTML to readable main text (FR-4).

use ego_tree::NodeRef;
use scraper::{Html, Node, Selector};

const SKIP: &[&str] = &[
    "script", "style", "noscript", "nav", "header", "footer", "aside", "form", "svg", "iframe",
    "template", "button", "select", "dialog", "canvas", "object", "video", "audio",
];
const BLOCK: &[&str] = &[
    "p",
    "div",
    "li",
    "ul",
    "ol",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "br",
    "tr",
    "table",
    "section",
    "article",
    "main",
    "pre",
    "blockquote",
    "figure",
    "figcaption",
    "dd",
    "dt",
    "hr",
];

pub struct Page {
    pub title: String,
    pub text: String,
}

pub fn extract(html: &str) -> Page {
    let doc = Html::parse_document(html);
    let sel = |s: &str| Selector::parse(s).expect("static selector");
    let title = doc
        .select(&sel("title"))
        .next()
        .map(|t| t.text().collect::<String>())
        .or_else(|| {
            doc.select(&sel(r#"meta[property="og:title"]"#))
                .next()
                .and_then(|m| m.value().attr("content").map(str::to_string))
        })
        .or_else(|| doc.select(&sel("h1")).next().map(|h| h.text().collect()))
        .map(|t| collapse(&t))
        .unwrap_or_default();

    // Prefer the largest article/main candidate; fall back to body.
    let mut best: Option<(usize, String)> = None;
    for s in ["article", "main", "[role=main]", "body"] {
        for el in doc.select(&sel(s)) {
            let mut raw = String::new();
            walk(*el, &mut raw);
            let text = normalize(&raw);
            let len = text.chars().count();
            if best.as_ref().is_none_or(|(l, _)| len > *l) {
                best = Some((len, text));
            }
        }
        // An article/main with real content wins over body chrome.
        if s != "body" && best.as_ref().is_some_and(|(l, _)| *l >= 200) {
            break;
        }
    }
    Page {
        title,
        text: best.map(|(_, t)| t).unwrap_or_default(),
    }
}

fn walk(node: NodeRef<'_, Node>, out: &mut String) {
    for child in node.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(e) => {
                let name = e.name();
                if SKIP.contains(&name)
                    || e.attr("hidden").is_some()
                    || e.attr("aria-hidden") == Some("true")
                {
                    continue;
                }
                let block = BLOCK.contains(&name);
                if block {
                    out.push('\n');
                }
                walk(child, out);
                if block {
                    out.push('\n');
                }
            }
            _ => {}
        }
    }
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize(raw: &str) -> String {
    raw.lines()
        .map(collapse)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Cut to at most `max` characters on a char boundary.
pub fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => s[..i].to_string(),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t12_main_text_only() {
        let html = r#"<html><head><title> Hello  Page </title><style>.x{}</style></head><body>
            <header>SITE HEADER</header><nav>Home | About</nav>
            <article><h1>Heading</h1><p>First paragraph with enough words to be the main content of this page, clearly more than the chrome around it and long enough to count as an article body for the extractor.</p><script>evil()</script><p>Second  paragraph.</p></article>
            <aside>Related links</aside><footer>(c) 2026</footer></body></html>"#;
        let p = extract(html);
        assert_eq!(p.title, "Hello Page");
        assert!(p.text.contains("First paragraph"));
        assert!(p.text.contains("Second paragraph."));
        for junk in [
            "SITE HEADER",
            "Home | About",
            "evil()",
            "Related links",
            "(c) 2026",
            ".x{}",
        ] {
            assert!(!p.text.contains(junk), "leaked {junk}");
        }
    }

    #[test]
    fn t12_body_fallback() {
        let p = extract("<html><body><div>Just a div</div></body></html>");
        assert_eq!(p.text, "Just a div");
    }

    #[test]
    fn t13_truncate_thai_on_char_boundary() {
        let s = "ภาษาไทยทดสอบ";
        assert_eq!(truncate_chars(s, 4), "ภาษา");
        assert_eq!(truncate_chars(s, 100), s);
        assert_eq!(truncate_chars("", 3), "");
    }
}
