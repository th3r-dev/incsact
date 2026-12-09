//! OCR (FR-8 to FR-10): input checks, the `--ocr-worker` HTTP service around the Tesseract
//! CLI, and the client incsact uses to reach it.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Semaphore;

pub const MAX_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_PIXELS: u64 = 40_000_000;
pub const TIMEOUT: Duration = Duration::from_secs(30);
pub const LANGS: &[&str] = &["eng", "tha"];
pub const DEFAULT_LANG: &str = "eng+tha";

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct OcrResult {
    pub text: String,
    /// Mean word confidence 0-100 from Tesseract; -1 when no words were found.
    pub confidence: f32,
}

/// Size, pixel count and format checks; run before Tesseract ever sees the bytes.
pub fn validate(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!(
            "image is {} bytes, over the {} MB cap",
            bytes.len(),
            MAX_BYTES / 1024 / 1024
        ));
    }
    use imagesize::ImageType::*;
    let kind = imagesize::image_type(bytes)
        .map_err(|_| "not a supported image (PNG, JPEG, WebP, GIF, BMP, TIFF)")?;
    if !matches!(kind, Png | Jpeg | Webp | Gif | Bmp | Tiff) {
        return Err(format!("image type {kind:?} is not supported"));
    }
    let size = imagesize::blob_size(bytes).map_err(|e| format!("cannot read image size: {e}"))?;
    let pixels = size.width as u64 * size.height as u64;
    if pixels > MAX_PIXELS {
        return Err(format!(
            "image is {}x{} ({} MP), over the 40 MP cap",
            size.width,
            size.height,
            pixels / 1_000_000
        ));
    }
    Ok(())
}

pub fn validate_lang(lang: &str) -> Result<(), String> {
    if !lang.is_empty() && lang.split('+').all(|l| LANGS.contains(&l)) {
        Ok(())
    } else {
        Err(format!("lang must be '+'-joined from {LANGS:?}"))
    }
}

/// Text plus mean confidence from Tesseract's TSV output.
pub fn parse_tsv(tsv: &str) -> OcrResult {
    let mut lines: Vec<String> = Vec::new();
    let mut key = None;
    let (mut sum, mut n) = (0f32, 0u32);
    for row in tsv.lines().skip(1) {
        let cols: Vec<&str> = row.split('\t').collect();
        if cols.len() < 12 || cols[0] != "5" {
            continue;
        }
        let word = cols[11].trim();
        if word.is_empty() {
            continue;
        }
        if let Ok(c) = cols[10].parse::<f32>()
            && c >= 0.0
        {
            sum += c;
            n += 1;
        }
        let k = (cols[2], cols[3], cols[4]); // block, paragraph, line
        if key != Some(k) {
            lines.push(String::new());
            key = Some(k);
        }
        let line = lines.last_mut().expect("pushed");
        // Tesseract splits Thai into single-character "words"; Thai uses no spaces between words.
        let joins_thai =
            line.chars().last().is_some_and(is_thai) && word.chars().next().is_some_and(is_thai);
        if !line.is_empty() && !joins_thai {
            line.push(' ');
        }
        line.push_str(word);
    }
    OcrResult {
        text: lines.join("\n"),
        confidence: if n == 0 { -1.0 } else { sum / n as f32 },
    }
}

fn is_thai(c: char) -> bool {
    ('\u{0E00}'..='\u{0E7F}').contains(&c)
}

/// Run `tesseract stdin stdout -l <lang> tsv` with a timeout; the child dies with the future.
pub async fn run_tesseract(bytes: &[u8], lang: &str) -> Result<OcrResult, String> {
    validate(bytes)?;
    validate_lang(lang)?;
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "-l", lang, "--psm", "3", "tsv"])
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("cannot start tesseract: {e}"))?;
    let mut stdin = child.stdin.take().expect("piped");
    let data = bytes.to_vec();
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&data).await;
    });
    let out = tokio::time::timeout(TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| "OCR timed out after 30 s".to_string())?
        .map_err(|e| format!("tesseract failed: {e}"))?;
    let _ = writer.await;
    if !out.status.success() {
        return Err(format!(
            "tesseract failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(parse_tsv(&String::from_utf8_lossy(&out.stdout)))
}

#[derive(Deserialize)]
struct LangQuery {
    lang: Option<String>,
}

/// The `--ocr-worker` service: `POST /ocr?lang=eng+tha` with the image as the body.
pub fn worker_router() -> Router {
    let permits = Arc::new(Semaphore::new(
        std::thread::available_parallelism().map_or(1, |n| n.get()),
    ));
    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/ocr", post(ocr_handler))
        .layer(DefaultBodyLimit::max(MAX_BYTES + 1))
        .with_state(permits)
}

async fn ocr_handler(
    State(permits): State<Arc<Semaphore>>,
    Query(q): Query<LangQuery>,
    body: Bytes,
) -> Result<Json<OcrResult>, (StatusCode, String)> {
    let lang = q.lang.unwrap_or_else(|| DEFAULT_LANG.into());
    validate_lang(&lang).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    validate(&body).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    let _permit = permits
        .acquire()
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "shutting down".into()))?;
    run_tesseract(&body, &lang)
        .await
        .map(Json)
        .map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, e))
}

/// Client side: check locally, then send to the worker.
pub async fn ocr_via_worker(
    client: &reqwest::Client,
    worker: &str,
    bytes: Vec<u8>,
    lang: &str,
) -> Result<OcrResult, String> {
    validate(&bytes)?;
    validate_lang(lang)?;
    let resp = client
        // `lang` passed the allowlist; only '+' needs escaping ('+' in a query string means space).
        .post(format!(
            "{}/ocr?lang={}",
            worker.trim_end_matches('/'),
            lang.replace('+', "%2B")
        ))
        .body(bytes)
        .timeout(TIMEOUT + Duration::from_secs(5))
        .send()
        .await
        .map_err(|e| format!("OCR worker unreachable: {}", crate::net::describe(e)))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!(
            "OCR failed ({status}): {}",
            resp.text().await.unwrap_or_default()
        ));
    }
    let body = resp
        .bytes()
        .await
        .map_err(|e| format!("OCR worker read failed: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| format!("OCR worker sent bad JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut v = vec![
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R',
        ];
        v.extend_from_slice(&w.to_be_bytes());
        v.extend_from_slice(&h.to_be_bytes());
        v.extend_from_slice(&[8, 2, 0, 0, 0, 0, 0, 0, 0]);
        v
    }

    #[test]
    fn t25_rejects_before_tesseract() {
        let mut big = png_header(10, 10);
        big.resize(MAX_BYTES + 1, 0);
        assert!(validate(&big).unwrap_err().contains("cap"));
        assert!(
            validate(&png_header(8000, 8000))
                .unwrap_err()
                .contains("40 MP")
        );
        assert!(validate(b"hello, I am text pretending to be a PNG").is_err());
        assert!(validate(&png_header(100, 100)).is_ok());
    }

    /// T-24: real Tesseract on the EN+TH fixture; skipped (with a note) when it isn't installed.
    #[tokio::test]
    async fn t24_real_tesseract_accuracy() {
        let has = std::process::Command::new("tesseract")
            .arg("--list-langs")
            .output();
        let ok = has.as_ref().is_ok_and(|o| {
            let l = String::from_utf8_lossy(&o.stdout).to_string()
                + &String::from_utf8_lossy(&o.stderr);
            l.lines().any(|x| x.trim() == "tha") && l.lines().any(|x| x.trim() == "eng")
        });
        if !ok {
            eprintln!(
                "NOTE: tesseract with eng+tha not installed; T-24 runs in the OCR container (L-6)"
            );
            return;
        }
        let png = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/ocr_en_th.png"
        ))
        .unwrap();
        let r = run_tesseract(&png, "eng+tha").await.unwrap();
        let english =
            "The quick brown fox jumps over the lazy dog Incsact reads text from images for agents";
        let words: Vec<&str> = english.split(' ').collect();
        let found = words.iter().filter(|w| r.text.contains(*w)).count();
        assert!(
            found * 10 >= words.len() * 9,
            "only {found}/{} English words in:\n{}",
            words.len(),
            r.text
        );
        for kw in ["สวัสดี", "ทดสอบ", "ราคา"] {
            assert!(
                r.text.contains(kw),
                "missing Thai keyword {kw} in:\n{}",
                r.text
            );
        }
    }

    #[test]
    fn t27_lang_allowlist() {
        for bad in ["eng;rm -rf /", "", "eng+", "../x", "deu"] {
            assert!(validate_lang(bad).is_err(), "{bad}");
        }
        for ok in ["eng", "tha", "eng+tha"] {
            assert!(validate_lang(ok).is_ok());
        }
    }

    #[test]
    fn tsv_to_lines() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   5\t1\t1\t1\t1\t1\t0\t0\t1\t1\t90\tHello\n\
                   5\t1\t1\t1\t1\t2\t0\t0\t1\t1\t80\tworld\n\
                   4\t1\t1\t1\t2\t0\t0\t0\t1\t1\t-1\t\n\
                   5\t1\t1\t1\t2\t1\t0\t0\t1\t1\t70\tสวัสดี\n";
        let r = parse_tsv(tsv);
        assert_eq!(r.text, "Hello world\nสวัสดี");
        let thai = "level\tp\tb\tpar\tl\tw\tx\ty\tw\th\tconf\ttext\n5\t1\t1\t1\t1\t1\t0\t0\t1\t1\t90\tส\n5\t1\t1\t1\t1\t2\t0\t0\t1\t1\t90\tวัส\n5\t1\t1\t1\t1\t3\t0\t0\t1\t1\t90\tดี\n5\t1\t1\t1\t1\t4\t0\t0\t1\t1\t90\tOK\n";
        assert_eq!(parse_tsv(thai).text, "สวัสดี OK");
        assert!((r.confidence - 80.0).abs() < 0.01);
    }
}
