mod api;
mod board;
mod config;
mod connect;
mod generate;
mod mcp;
mod openapi;
mod probe;
mod video;
mod thumbs;
mod ops;
#[cfg(all(feature = "app", target_os = "macos"))]
mod window;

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
use tower_http::compression::{CompressionLayer, predicate::{DefaultPredicate, NotForContentType, Predicate}};

const DEFAULT_PORT: u16 = 7878;

// ---------- static frontend ----------

const HTML: &str = "text/html; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";

/// The UI's files, built into the app: where each is served, its type and content.
const UI: &[(&str, &str, &str)] = &[
    ("/", HTML, include_str!("../web/index.html")),
    ("/app.js", JS, include_str!("../web/app.js")),
    ("/style.css", CSS, include_str!("../web/style.css")),
    ("/undo.js", JS, include_str!("../web/undo.js")),
    ("/labels.js", JS, include_str!("../web/labels.js")),
    ("/labels.css", CSS, include_str!("../web/labels.css")),
    ("/generations.js", JS, include_str!("../web/generations.js")),
    ("/generations.css", CSS, include_str!("../web/generations.css")),
    ("/pages.js", JS, include_str!("../web/pages.js")),
    ("/pages.css", CSS, include_str!("../web/pages.css")),
    ("/refs.js", JS, include_str!("../web/refs.js")),
    ("/refs.css", CSS, include_str!("../web/refs.css")),
    ("/video.js", JS, include_str!("../web/video.js")),
    ("/connect.js", JS, include_str!("../web/connect.js")),
    ("/zones.js", JS, include_str!("../web/zones.js")),
    ("/scene.js", JS, include_str!("../web/scene.js")),
    ("/render.js", JS, include_str!("../web/render.js")),
    ("/cards.js", JS, include_str!("../web/cards.js")),
    ("/zones.css", CSS, include_str!("../web/zones.css")),
    ("/video.css", CSS, include_str!("../web/video.css")),
];

/// A tag for each file that changes with its content, so a browser that has it
/// already gets a tiny "unchanged" reply instead of the whole file on every visit.
static UI_TAGS: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| UI.iter().map(|f| content_tag(f.2)).collect());

/// Changes when any of the UI's files do: open pages then load the new ones.
pub static UI_VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| content_tag(&UI_TAGS.concat()).trim_matches('"').to_string());

fn ui_file(n: usize, req: &HeaderMap) -> Response {
    let ((_, mime, body), etag) = (UI[n], UI_TAGS[n].as_str());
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

// ---------- server ----------

fn router(state: Shared) -> Router {
    let mut ui = Router::new();
    for (n, (path, ..)) in UI.iter().enumerate() {
        ui = ui.route(path, get(move |h: HeaderMap| async move { ui_file(n, &h) }));
    }
    ui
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
        .route("/api/items", get(api::list_items))
        .route("/api/tags", post(api::create_tag))
        .route("/api/zones", post(api::create_zone))
        .route("/api/zones/{id}", axum::routing::patch(api::update_zone).delete(api::delete_zone))
        .route("/api/pages", post(api::create_page))
        .route("/api/pages/{id}", axum::routing::patch(api::rename_page).delete(api::delete_page))
        .route("/api/tags/{id}", axum::routing::patch(api::update_tag).delete(api::delete_tag))
        .route("/api/generations", get(api::generations))
        .route("/api/images/models", get(generate::list_models))
        .route("/api/images/generate", post(generate::generate_image))
        .route("/api/videos/models", get(video::list_models))
        .route("/api/videos/generate", post(video::generate_video))
        .route("/api/generations/{id}/placeholder", axum::routing::delete(video::dismiss_failed))
        .route("/api/items/{id}/show", post(api::show_item))
        .route("/api/items/{id}/poster", post(api::set_poster))
        .route("/api/settings", get(generate::get_settings))
        .route("/api/connect/{id}/start", post(connect::start))
        .route("/api/connect/{id}", get(connect::status).post(connect::paste))
        .route("/oauth/openrouter", get(connect::callback))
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
        // smaller (images, videos and live-update streams are left as they are).
        .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(NotForContentType::const_new("video/"))))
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
    if let Some(b) = &state.app.lock().await.board {
        video::resume(&state, b);
    }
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

/// Built as the macOS app (`cargo app`): the board opens in a window of its own.
const IN_A_WINDOW: bool = cfg!(all(feature = "app", target_os = "macos"));

fn main() {
    let runtime = tokio::runtime::Runtime::new().expect("couldn't start");
    let window = runtime.block_on(run());
    #[cfg(all(feature = "app", target_os = "macos"))]
    if let Some(url) = window {
        window::show(url, runtime);
    }
    #[cfg(not(all(feature = "app", target_os = "macos")))]
    let _ = (window, runtime);
}

/// Does what was asked for. -> the address to show in the app's window, if it has one.
async fn run() -> Option<String> {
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
                return None;
            }
            // (what older macOS adds when an app is opened from the Finder)
            a if a.starts_with("-psn_") => {}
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
        return None;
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
        if open && IN_A_WINDOW {
            return Some(url);
        }
        if open {
            open_browser(&url);
        }
        return None;
    }

    let state = start_server(port, board, open && !IN_A_WINDOW).await;
    if open && IN_A_WINDOW {
        return Some(format!("http://127.0.0.1:{}", state.port));
    }
    eprintln!("  (Ctrl+C to stop)");
    let _ = tokio::signal::ctrl_c().await;
    None
}

/// Frame timings sent by a page opened with `?perf` (see app.js): printed so
/// slowness on a real phone can be measured instead of guessed.
async fn debug_perf(body: String) -> axum::http::StatusCode {
    eprintln!("perf {}", body.chars().take(2000).collect::<String>());
    axum::http::StatusCode::NO_CONTENT
}
