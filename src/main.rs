use std::net::SocketAddr;

use incsact::net::Config;
use incsact::server::{Ctx, Incsact};
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use rmcp::ServiceExt;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "incsact: web research MCP server

USAGE:
  incsact [--host H] [--port N]   MCP over streamable HTTP at /mcp (default 127.0.0.1:8930)
  incsact --stdio                 MCP over stdin/stdout
  incsact --ocr-worker [--port N] OCR worker: POST /ocr (default port 8080)
  incsact --selftest              offline checks; exit code = failures

ENV: INCSACT_BROWSER_URL, INCSACT_OCR_URL, INCSACT_IMAGE_MODE=ocr|both,
     INCSACT_TIMEOUT_MS, INCSACT_MAX_CONTENT, INCSACT_HOST, INCSACT_PORT, RUST_LOG";

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    if has("--help") || has("-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if has("--version") {
        println!("incsact {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--selftest") {
        std::process::exit(incsact::selftest::run().min(255) as i32);
    }
    // Logs go to stderr so stdio mode keeps stdout for MCP.
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "incsact=info".into()))
        .with_writer(std::io::stderr)
        .init();

    let host = value("--host").or_else(|| std::env::var("INCSACT_HOST").ok()).unwrap_or_else(|| "127.0.0.1".into());
    let port_arg = value("--port").or_else(|| std::env::var("INCSACT_PORT").ok());

    if has("--ocr-worker") {
        let port: u16 = port_arg.map_or(Ok(8080), |p| p.parse())?;
        let addr: SocketAddr = format!("{host}:{port}").parse()?;
        let listener = tokio::net::TcpListener::bind(addr).await?;
        tracing::info!("OCR worker on http://{addr}/ocr");
        axum::serve(listener, incsact::ocr::worker_router()).with_graceful_shutdown(shutdown()).await?;
        return Ok(());
    }

    let ctx = Ctx::new(Config::from_env());
    if has("--stdio") {
        let svc = Incsact::new(ctx).serve(rmcp::transport::stdio()).await?;
        svc.waiting().await?;
        return Ok(());
    }

    let port: u16 = port_arg.map_or(Ok(8930), |p| p.parse())?;
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let config = StreamableHttpServerConfig::default()
        .with_allowed_hosts(["localhost", "127.0.0.1", "::1", "incsact"].map(String::from))
        .with_allowed_origins([format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}")]);
    let ct = config.cancellation_token.clone();
    let service: StreamableHttpService<Incsact, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(Incsact::new(ctx.clone())), Default::default(), config);
    let router = axum::Router::new().route_service("/mcp", service);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("incsact MCP on http://{addr}/mcp");
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            shutdown().await;
            ct.cancel();
        })
        .await?;
    Ok(())
}

async fn shutdown() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! { _ = ctrl_c => {}, _ = term.recv() => {} }
    }
    #[cfg(not(unix))]
    let _ = ctrl_c.await;
}
