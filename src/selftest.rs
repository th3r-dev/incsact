//! `incsact --selftest` (FR-12): offline checks of the guard, extractor and parsers.

use url::Url;

use crate::{extract, guard, search};

const BING: &str = r#"<ol><li class="b_algo"><h2><a href="https://www.bing.com/ck/a?!&&p=x&u=a1aHR0cHM6Ly90b2tpby5ycy8&ntb=1">Tokio - An asynchronous Rust runtime</a></h2><div class="b_caption"><p>Tokio is a runtime for Rust.</p></div></li></ol>"#;
const DDG: &str = r#"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Ftokio.rs%2F">Tokio</a><a class="result__snippet">Rust runtime</a></div>"#;

/// Returns the number of failed checks (the caller caps the exit code at 255).
pub fn run() -> u32 {
    let checks: Vec<(&str, bool)> = vec![
        (
            "guard: 127.0.0.1 blocked",
            !guard::is_public("127.0.0.1".parse().unwrap()),
        ),
        (
            "guard: 169.254.169.254 blocked",
            !guard::is_public("169.254.169.254".parse().unwrap()),
        ),
        (
            "guard: fd00::1 blocked",
            !guard::is_public("fd00::1".parse().unwrap()),
        ),
        (
            "guard: ::ffff:10.0.0.1 blocked",
            !guard::is_public("::ffff:10.0.0.1".parse().unwrap()),
        ),
        (
            "guard: 1.1.1.1 allowed",
            guard::is_public("1.1.1.1".parse().unwrap()),
        ),
        (
            "guard: file:// blocked",
            guard::check_url(&Url::parse("file:///etc/passwd").unwrap(), false).is_err(),
        ),
        (
            "guard: http://2130706433/ blocked",
            guard::check_url(&Url::parse("http://2130706433/").unwrap(), false).is_err(),
        ),
        ("extract: drops nav/script", {
            let p = extract::extract(
                "<title>T</title><body><nav>menu</nav><p>body text</p><script>x()</script></body>",
            );
            p.title == "T" && p.text == "body text"
        }),
        (
            "extract: Thai-safe truncate",
            extract::truncate_chars("ภาษาไทย", 3) == "ภาษ",
        ),
        (
            "search: bing parse + unwrap",
            search::parse_bing(BING)
                .first()
                .is_some_and(|h| h.url == "https://tokio.rs/"),
        ),
        (
            "search: ddg parse + unwrap",
            search::parse_ddg(DDG)
                .first()
                .is_some_and(|h| h.url == "https://tokio.rs/"),
        ),
        (
            "search: relevance gate",
            search::accept("tokio rust", search::parse_bing(BING), 5).is_ok(),
        ),
    ];
    let mut failed = 0;
    for (name, ok) in checks {
        println!("{} {name}", if ok { "PASS" } else { "FAIL" });
        failed += u32::from(!ok);
    }
    println!("{failed} failed");
    failed
}
