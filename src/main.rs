mod api;
mod board;
mod config;
mod generate;
mod mcp;
mod openapi;
mod thumbs;
mod ops;

use axum::{
    Router,
    extract::DefaultBodyLimit,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
    routing::{any, get, post, put},
};
use board::Board;
use config::Config;
use ops::{ApiError, App, AppState, MAX_UPLOAD, Shared};
use std::{
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::Mutex;

const DEFAULT_PORT: u16 = 7878;

// ---------- static frontend ----------

/// One of the UI's files, built into the app. It carries a tag that changes
/// with its content, so a browser that has it already gets a tiny "unchanged"
/// reply instead of the whole file on every visit.
fn ui_file(body: &'static str, mime: &'static str, etag: &std::sync::LazyLock<String>, req: &HeaderMap) -> Response {
    let etag: &str = etag;
    let tag = header::HeaderValue::from_str(etag).unwrap();
    if req.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|t| t.trim() == etag)) {
        return (axum::http::StatusCode::NOT_MODIFIED, [(header::ETAG, tag)]).into_response();
    }
    ([(header::CONTENT_TYPE, header::HeaderValue::from_static(mime)), (header::ETAG, tag)], body).into_response()
}

fn content_tag(body: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in body.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("\"{h:016x}\"")
}

/// The UI's scripts and styles, by name.
macro_rules! asset {
    ($name:ident, $file:literal, $mime:literal) => {
        async fn $name(req: HeaderMap) -> Response {
            const BODY: &str = include_str!(concat!("../web/", $file));
            static TAG: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| content_tag(BODY));
            ui_file(BODY, $mime, &TAG, &req)
        }
    };
}
asset!(index_html, "index.html", "text/html; charset=utf-8");
asset!(app_js, "app.js", "text/javascript; charset=utf-8");
asset!(style_css, "style.css", "text/css; charset=utf-8");
asset!(undo_js, "undo.js", "text/javascript; charset=utf-8");
asset!(labels_js, "labels.js", "text/javascript; charset=utf-8");
asset!(labels_css, "labels.css", "text/css; charset=utf-8");
asset!(generations_js, "generations.js", "text/javascript; charset=utf-8");
asset!(generations_css, "generations.css", "text/css; charset=utf-8");
asset!(pages_js, "pages.js", "text/javascript; charset=utf-8");
asset!(pages_css, "pages.css", "text/css; charset=utf-8");
asset!(refs_js, "refs.js", "text/javascript; charset=utf-8");
asset!(refs_css, "refs.css", "text/css; charset=utf-8");

// ---------- server ----------

fn router(state: Shared) -> Router {
    Router::new()
        .route("/", get(index_html))
        .route("/app.js", get(app_js))
        .route("/style.css", get(style_css))
        .route("/undo.js", get(undo_js))
        .route("/labels.js", get(labels_js))
        .route("/labels.css", get(labels_css))
        .route("/generations.js", get(generations_js))
        .route("/generations.css", get(generations_css))
        .route("/pages.js", get(pages_js))
        .route("/pages.css", get(pages_css))
        .route("/refs.js", get(refs_js))
        .route("/refs.css", get(refs_css))
        .route("/openapi.json", get(openapi::spec))
        // boards
        .route("/api/state", get(api::state))
        .route("/api/boards", get(api::boards))
        .route("/api/board", get(api::current_board))
        .route("/api/open", post(api::open_board))
        .route("/api/create", post(api::create_board))
        .route("/api/close", post(api::close_board))
        .route("/api/boards/{name}", axum::routing::patch(api::rename_board).delete(api::delete_board))
        .route("/api/sync", post(api::sync))
        .route("/api/debug/perf", post(debug_perf))
        // items
        .route("/api/texts", post(api::add_text))
        .route("/api/images", post(api::upload_image))
        .route("/api/images/url", post(api::image_from_url))
        .route("/api/items/restore", post(api::restore_item))
        .route("/api/tags", post(api::create_tag))
        .route("/api/pages", post(api::create_page))
        .route("/api/pages/{id}", axum::routing::patch(api::rename_page).delete(api::delete_page))
        .route("/api/tags/{id}", axum::routing::patch(api::update_tag).delete(api::delete_tag))
        .route("/api/generations", get(api::generations))
        .route("/api/images/models", get(generate::list_models))
        .route("/api/images/generate", post(generate::generate_image))
        .route("/api/settings", get(generate::get_settings))
        .route("/api/settings/openrouter", put(generate::set_key).delete(generate::remove_key))
        .route("/api/items/{id}", get(api::get_item).patch(api::update_item).delete(api::delete_item))
        .route("/api/{*rest}", any(api::not_found_api))
        // files
        .route("/files/{*path}", get(api::board_file))
        .route("/preview", get(api::preview_file))
        // MCP (streamable HTTP)
        .route("/mcp", post(mcp::http_post).get(mcp::http_other).delete(mcp::http_other))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
        .layer(axum::middleware::map_response(no_stale_ui))
        // Board data, scripts and styles are text: compressed they're 4-5x
        // smaller (images and live-update streams are left as they are).
        .layer(tower_http::compression::CompressionLayer::new())
        .with_state(state)
}

/// The UI's own files (page, scripts, styles) change with every new version of
/// the app. Without this, browsers (iPhone Safari especially) may keep using
/// an old copy for a while; `no-cache` makes them check for a new one each time.
async fn no_stale_ui(mut resp: axum::response::Response) -> axum::response::Response {
    let h = resp.headers_mut();
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-cache"));
    }
    resp
}

/// Start the web server in the background and return its state.
pub async fn start_server(port: u16, board: Option<String>, open: bool) -> Shared {
    let mut app = App { board: None, config: Config::load() };
    // The board asked for, or the one open last (if it's still there).
    let start = board.or_else(|| app.config.last.clone().filter(|n| ops::board_dir(n).is_ok()));
    if let Some(name) = start {
        match ops::board_dir(&name).and_then(|d| Board::open(&d).map_err(ApiError::from)) {
            Ok(b) => {
                app.config.touch(&b.root.file_name().unwrap_or_default().to_string_lossy());
                app.board = Some(b);
            }
            Err(e) => eprintln!("Could not open the board \"{name}\": {}", e.1),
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
    eprintln!("  Boards: {}", crate::config::library().display());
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
moodboard - a local mood board

USAGE:
  moodboard [OPTIONS] [BOARD]    start the app (opens your browser)
  moodboard mcp [--port <PORT>]  MCP server over stdin/stdout, for AI assistants

  BOARD           name of a board to open on start (default: the one open last)

OPTIONS:
  --port <PORT>      port to listen on (default 7878)
  --no-open          don't open the browser automatically
  --library <DIR>    keep boards in DIR instead of the usual place (also: MOODBOARD_LIBRARY)
  -h, --help         show this help

Boards are kept in the app's data folder, one folder per board:
  macOS    ~/Library/Application Support/moodboard/boards
  Linux    ~/.local/share/moodboard/boards
  Windows  %LOCALAPPDATA%\\moodboard\\boards

The running app also serves MCP over HTTP at http://127.0.0.1:7878/mcp
and a REST API under /api, described at http://127.0.0.1:7878/openapi.json.
";

#[tokio::main]
async fn main() {
    let mut port = DEFAULT_PORT;
    let mut open = true;
    let mut mcp_mode = false;
    let mut board: Option<String> = None;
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
            "--library" => match args.next() {
                Some(dir) => config::set_library(PathBuf::from(dir)),
                None => {
                    eprintln!("--library needs a folder");
                    std::process::exit(2)
                }
            },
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
            a => board = Some(a.to_string()),
        }
    }

    if mcp_mode {
        mcp::stdio(port).await;
        return;
    }

    if is_running(port).await {
        let url = format!("http://127.0.0.1:{port}");
        eprintln!("Moodboard is already running at {url}");
        if let Some(name) = board {
            let _ = reqwest::Client::new()
                .post(format!("{url}/api/open"))
                .json(&serde_json::json!({ "name": name }))
                .send()
                .await;
        }
        if open {
            open_browser(&url);
        }
        return;
    }

    start_server(port, board, open).await;
    eprintln!("  (Ctrl+C to stop)");
    let _ = tokio::signal::ctrl_c().await;
}

/// Frame timings sent by a page opened with `?perf` (see app.js): printed so
/// slowness on a real phone can be measured instead of guessed.
async fn debug_perf(body: String) -> axum::http::StatusCode {
    eprintln!("perf {}", body.chars().take(2000).collect::<String>());
    axum::http::StatusCode::NO_CONTENT
}
