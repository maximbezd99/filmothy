use crate::app::{AppState, Settings, Shared};
use crate::auth::Auth;
use crate::config::Config;
use crate::{http, mcp};
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

pub struct Env {
    pub library: PathBuf,
    pub video_poll: Duration,
    pub patience: Duration,
    pub openrouter_key: Option<String>,
    pub openrouter_base: Option<String>,
    pub log_files: bool,
    /// `None`: nobody needs to sign in.
    pub auth: Option<Auth>,
}

pub async fn start_server(port: u16, board: Option<String>, open: bool, env: Env) -> Shared {
    let listener = bind(port).await;
    let port = listener.local_addr().unwrap().port();
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; filmothy/0.1)")
        .timeout(Duration::from_secs(30))
        .build()
        .expect("http client");
    let ui = http::ui::Ui::default();
    let settings = Settings {
        library: env.library, video_poll: env.video_poll, patience: env.patience, env_key: env.openrouter_key, openrouter_base: env.openrouter_base,
        log_files: env.log_files, ui_version: ui.version.clone(),
    };
    let state = Arc::new(AppState::new(settings, Config::load(), http, port));
    state.start().await;
    let mut router = http::router(state.clone(), ui, mcp::routes());
    let who = env.auth.as_ref().map(|a| a.username().to_string());
    if let Some(auth) = env.auth {
        router = http::behind(auth, router);
    }
    let service = router.into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

    let url = address(port, None);
    eprintln!("Filmothy running at {url}");
    eprintln!("  MCP endpoint: {url}/mcp");
    eprintln!("  Boards: {}", state.library.dir.display());
    if let Some(cfg) = Config::file() {
        eprintln!("  Settings: {}", cfg.display());
    }
    if let Some(who) = who {
        eprintln!("  Only for who signs in, as {who}");
    }
    if open {
        open_browser(&address(port, board.as_deref()));
    }
    state
}

/// Where the app's page is, showing that board.
pub fn address(port: u16, board: Option<&str>) -> String {
    format!("http://127.0.0.1:{port}{}", board.map_or(String::new(), |b| format!("/#{b}")))
}

async fn bind(port: u16) -> tokio::net::TcpListener {
    for p in port..port.saturating_add(20) {
        // Every network interface, so other devices can reach it.
        if let Ok(l) = tokio::net::TcpListener::bind(("0.0.0.0", p)).await {
            return l;
        }
    }
    eprintln!("No free port found starting at {port}");
    std::process::exit(1)
}

pub async fn is_running(port: u16) -> bool {
    let client = reqwest::Client::builder().timeout(Duration::from_millis(800)).build().unwrap();
    match client.post(format!("http://127.0.0.1:{port}/api/sync")).send().await {
        Ok(r) if r.status() == reqwest::StatusCode::UNAUTHORIZED => {
            r.headers().get("www-authenticate").and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("filmothy"))
        }
        Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.is_ok_and(|v| v.get("rev").is_some()),
        _ => false,
    }
}

pub fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    // Not `cmd /C start`, which takes the `&` in an address for the end of a command.
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if r.is_err() {
        eprintln!("Could not open a browser automatically; open {url} yourself.");
    }
}
