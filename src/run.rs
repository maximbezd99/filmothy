//! Starting the app: the state, the workers, the web server.

use crate::app::{AppState, Settings, Shared};
use crate::config::Config;
use crate::{http, mcp};
use std::{path::PathBuf, sync::Arc, time::Duration};

/// What the app is started with, from the command line and the environment.
pub struct Env {
    /// The folder holding every board.
    pub library: PathBuf,
    /// How often a video being made is asked about.
    pub poll: Duration,
    /// An OpenRouter key, if there's none in a key file.
    pub openrouter_key: Option<String>,
    /// Another address for OpenRouter's API.
    pub openrouter_base: Option<String>,
    /// Say which files are served.
    pub log_files: bool,
}

/// Start the web server in the background, with the board called `board` (or
/// the one open last) open, and return the app.
pub async fn start_server(port: u16, board: Option<String>, open: bool, env: Env) -> Shared {
    let listener = bind(port).await;
    let port = listener.local_addr().unwrap().port();
    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; moodboard/0.1)")
        .timeout(Duration::from_secs(30))
        .build()
        .expect("http client");
    let ui = http::ui::Ui::default();
    let settings = Settings {
        library: env.library, poll: env.poll, env_key: env.openrouter_key, openrouter_base: env.openrouter_base,
        log_files: env.log_files, ui_version: ui.version(),
    };
    let state = Arc::new(AppState::new(settings, Config::load(), http, port));
    state.open_first(board).await;
    state.start().await;
    let router = http::router(state.clone(), ui, mcp::routes());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let url = format!("http://127.0.0.1:{port}");
    eprintln!("Moodboard running at {url}");
    eprintln!("  MCP endpoint: {url}/mcp");
    eprintln!("  Boards: {}", state.library.dir.display());
    if let Some(cfg) = Config::file() {
        eprintln!("  Settings: {}", cfg.display());
    }
    if open {
        open_browser(&url);
    }
    state
}

async fn bind(port: u16) -> tokio::net::TcpListener {
    for p in port..port.saturating_add(20) {
        // Every network interface, so other devices (e.g. over Tailscale) can reach it.
        if let Ok(l) = tokio::net::TcpListener::bind(("0.0.0.0", p)).await {
            return l;
        }
    }
    eprintln!("No free port found starting at {port}");
    std::process::exit(1)
}

/// Is a Moodboard app already serving on this port?
pub async fn is_running(port: u16) -> bool {
    let client = reqwest::Client::builder().timeout(Duration::from_millis(800)).build().unwrap();
    match client.post(format!("http://127.0.0.1:{port}/api/sync")).send().await {
        Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.is_ok_and(|v| v.get("rev").is_some()),
        _ => false,
    }
}

pub fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let r = std::process::Command::new("xdg-open").arg(url).spawn();
    if r.is_err() {
        eprintln!("Could not open a browser automatically; open {url} yourself.");
    }
}
