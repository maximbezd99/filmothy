mod api;
mod board;
mod config;
mod mcp;
mod openapi;
mod ops;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::header,
    response::IntoResponse,
    routing::{any, get, post},
};
use board::Board;
use config::Config;
use ops::{App, AppState, MAX_UPLOAD, Shared};
use std::{
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::Mutex;

const DEFAULT_PORT: u16 = 7878;

// ---------- static frontend ----------

async fn index_html() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], include_str!("../web/index.html"))
}
async fn app_js() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/javascript; charset=utf-8")], include_str!("../web/app.js"))
}
async fn style_css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], include_str!("../web/style.css"))
}

// ---------- server ----------

fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(index_html))
        .route("/app.js", get(app_js))
        .route("/style.css", get(style_css))
        .route("/openapi.json", get(openapi::spec))
        // boards
        .route("/api/state", get(api::state))
        .route("/api/boards", get(api::boards))
        .route("/api/board", get(api::current_board))
        .route("/api/open", post(api::open_board))
        .route("/api/create", post(api::create_board))
        .route("/api/close", post(api::close_board))
        .route("/api/sync", post(api::sync))
        .route("/api/recents/forget", post(api::forget_recent))
        .route("/api/browse", get(api::browse))
        .route("/api/mkdir", post(api::mkdir))
        // items
        .route("/api/texts", post(api::add_text))
        .route("/api/images", post(api::upload_image))
        .route("/api/images/url", post(api::image_from_url))
        .route("/api/items/{id}", get(api::get_item).patch(api::update_item).delete(api::delete_item))
        .route("/api/{*rest}", any(api::not_found_api))
        // files
        .route("/files/{*path}", get(api::board_file))
        .route("/preview", get(api::preview_file))
        // MCP (streamable HTTP)
        .route("/mcp", post(mcp::http_post).get(mcp::http_other).delete(mcp::http_other))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
        .with_state(state)
}

/// Start the web server in the background and return its state.
pub async fn start_server(port: u16, folder: Option<PathBuf>, open: bool) -> Shared {
    let mut app = App { board: None, config: Config::load() };
    let start = folder.or_else(|| app.config.last.clone().filter(|p| Board::is_board(p)));
    if let Some(dir) = start {
        match Board::open(&dir) {
            Ok(b) => {
                app.config.touch(b.root.clone());
                app.board = Some(b);
            }
            Err(e) => eprintln!("Could not open {}: {e}", dir.display()),
        }
    }

    let listener = bind(port).await;
    let port = listener.local_addr().unwrap().port();

    let http = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; moodboard/0.1)")
        .timeout(Duration::from_secs(30))
        .build()
        .expect("http client");
    let state = Arc::new(AppState { app: Mutex::new(app), http, port });
    let r = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, r).await.unwrap() });

    let url = format!("http://127.0.0.1:{port}");
    eprintln!("Moodboard running at {url}");
    eprintln!("  MCP endpoint: {url}/mcp");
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
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", p)).await {
            return l;
        }
    }
    eprintln!("No free port found starting at {port}");
    std::process::exit(1)
}

/// Is a Moodboard app already serving on this port?
pub async fn is_running(port: u16) -> bool {
    let client = reqwest::Client::builder().timeout(Duration::from_millis(800)).build().unwrap();
    let resp = client
        .post(format!("http://127.0.0.1:{port}/api/sync"))
        .send()
        .await;
    match resp {
        Ok(r) if r.status().is_success() => r.json::<serde_json::Value>().await.is_ok_and(|v| v.get("rev").is_some()),
        _ => false,
    }
}

fn open_browser(url: &str) {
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

// ---------- main ----------

const HELP: &str = "\
moodboard - a local, folder-based mood board

USAGE:
  moodboard [OPTIONS] [FOLDER]   start the app (opens your browser)
  moodboard mcp [--port <PORT>]  MCP server over stdin/stdout, for AI assistants

  FOLDER          board folder to open on start (created as a board if needed)

OPTIONS:
  --port <PORT>   port to listen on (default 7878)
  --no-open       don't open the browser automatically
  -h, --help      show this help

The running app also serves MCP over HTTP at http://127.0.0.1:7878/mcp
and a REST API under /api, described at http://127.0.0.1:7878/openapi.json.
";

#[tokio::main]
async fn main() {
    let mut port = DEFAULT_PORT;
    let mut open = true;
    let mut mcp_mode = false;
    let mut folder: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some("mcp") {
        mcp_mode = true;
        args.next();
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return;
            }
            "--no-open" => open = false,
            "--port" => {
                port = args.next().and_then(|p| p.parse().ok()).unwrap_or_else(|| {
                    eprintln!("--port needs a number");
                    std::process::exit(2)
                })
            }
            a if a.starts_with('-') => {
                eprintln!("unknown option {a}\n\n{HELP}");
                std::process::exit(2)
            }
            a => folder = Some(PathBuf::from(a)),
        }
    }

    if mcp_mode {
        mcp::stdio(port).await;
        return;
    }

    if is_running(port).await {
        let url = format!("http://127.0.0.1:{port}");
        eprintln!("Moodboard is already running at {url}");
        if let Some(dir) = folder {
            let _ = reqwest::Client::new()
                .post(format!("{url}/api/open"))
                .json(&serde_json::json!({ "path": dir.canonicalize().unwrap_or(dir) }))
                .send()
                .await;
        }
        if open {
            open_browser(&url);
        }
        return;
    }

    start_server(port, folder, open).await;
    eprintln!("  (Ctrl+C to stop)");
    let _ = tokio::signal::ctrl_c().await;
}
