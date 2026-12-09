//! MCP client to the playwright-mcp sidecar (FR-2, FR-5, FR-7).

use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult, JsonObject, Tool};
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use serde_json::{Value, json};
use tokio::sync::Mutex;

const FALLBACK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

pub struct Browser {
    url: String,
    conn: Mutex<Option<RunningService<RoleClient, ()>>>,
    /// Fallback navigations share the one browser page; run them one at a time.
    pub page: Mutex<()>,
}

impl Browser {
    pub fn new(url: String) -> Self {
        Self {
            url,
            conn: Mutex::new(None),
            page: Mutex::new(()),
        }
    }

    async fn peer(&self) -> Result<rmcp::Peer<RoleClient>, String> {
        let mut conn = self.conn.lock().await;
        if conn.as_ref().is_none_or(|c| c.is_closed()) {
            let transport = StreamableHttpClientTransport::from_uri(self.url.as_str());
            let svc = ().serve(transport).await.map_err(|e| format!("browser unavailable: {e}"))?;
            *conn = Some(svc);
        }
        Ok(conn.as_ref().expect("connected").peer().clone())
    }

    async fn reset(&self) {
        if let Some(c) = self.conn.lock().await.take() {
            let _ = c.cancel().await;
        }
    }

    /// Upstream tools; empty when the browser is unreachable.
    pub async fn tools(&self) -> Vec<Tool> {
        for _ in 0..2 {
            match self.peer().await {
                Ok(p) => match p.list_all_tools().await {
                    Ok(t) => return t,
                    Err(_) => self.reset().await,
                },
                Err(_) => return Vec::new(),
            }
        }
        Vec::new()
    }

    /// Call an upstream tool, reconnecting once if the session dropped.
    pub async fn call(&self, name: &str, args: JsonObject) -> Result<CallToolResult, String> {
        let mut last = String::new();
        for _ in 0..2 {
            let peer = self.peer().await?;
            let params = CallToolRequestParams::new(name.to_string()).with_arguments(args.clone());
            match peer.call_tool(params).await {
                Ok(r) => return Ok(r),
                Err(e) => {
                    last = format!("browser call {name} failed: {e}");
                    self.reset().await;
                }
            }
        }
        Err(last)
    }

    /// Navigate, then evaluate `function` in the page; returns its JSON value.
    pub async fn navigate_eval(&self, url: &str, function: &str) -> Result<Value, String> {
        // playwright-mcp waits up to 60 s for a navigation; a fallback should give up sooner.
        tokio::time::timeout(FALLBACK_TIMEOUT, self.navigate_eval_inner(url, function))
            .await
            .map_err(|_| {
                format!(
                    "browser gave no answer within {} s",
                    FALLBACK_TIMEOUT.as_secs()
                )
            })?
    }

    async fn navigate_eval_inner(&self, url: &str, function: &str) -> Result<Value, String> {
        let _page = self.page.lock().await;
        let nav = self
            .call("browser_navigate", obj(json!({ "url": url })))
            .await?;
        if nav.is_error == Some(true) {
            return Err(format!("browser_navigate failed: {}", text_of(&nav)));
        }
        let res = self
            .call("browser_evaluate", obj(json!({ "function": function })))
            .await?;
        if res.is_error == Some(true) {
            return Err(format!("browser_evaluate failed: {}", text_of(&res)));
        }
        parse_eval(&text_of(&res)).ok_or_else(|| "browser_evaluate returned no JSON".into())
    }
}

pub fn obj(v: Value) -> JsonObject {
    match v {
        Value::Object(m) => m,
        _ => JsonObject::new(),
    }
}

pub fn text_of(r: &CallToolResult) -> String {
    r.content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.as_str()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// playwright-mcp wraps evaluate output in markdown (`### Result` + fenced JSON). Take the
/// first JSON value found, tolerating either a bare value or a fenced block.
pub fn parse_eval(text: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(text.trim()) {
        return Some(v);
    }
    let body = text.split("### Result").nth(1).unwrap_or(text);
    let body = body.split("###").next().unwrap_or(body);
    let start = body.find(['{', '[', '"'])?;
    let mut de = serde_json::Deserializer::from_str(&body[start..]).into_iter::<Value>();
    let v = de.next()?.ok()?;
    // A JSON string that itself holds JSON (evaluate returned JSON.stringify).
    if let Value::String(s) = &v
        && let Ok(inner) = serde_json::from_str::<Value>(s)
    {
        return Some(inner);
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_eval_forms() {
        assert_eq!(parse_eval(r#"{"a":1}"#), Some(json!({"a":1})));
        let md = "### Result\n```json\n[{\"title\":\"T\"}]\n```\n### Ran Playwright code\n```js\nawait page.evaluate()\n```";
        assert_eq!(parse_eval(md), Some(json!([{"title":"T"}])));
        assert_eq!(
            parse_eval("### Result\n\"{\\\"x\\\":2}\""),
            Some(json!({"x":2}))
        );
        assert_eq!(parse_eval("### Result\nundefined"), None);
    }
}
