//! Board operations shared by the REST API (`api.rs`) and MCP (`mcp.rs`).
//! Everything acts on the board that is currently open in the app.

use crate::board::{self, Board, Item, ItemPatch, Kind, Place, display_path};
use crate::config::Config;
use axum::{
    Json,
    body::Bytes,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;
use serde_json::{Value, json};
use std::{fs, path::PathBuf, sync::Arc};
use tokio::sync::Mutex;

pub const MAX_UPLOAD: usize = 200 * 1024 * 1024;

pub struct App {
    pub board: Option<Board>,
    pub config: Config,
}

pub struct AppState {
    pub app: Mutex<App>,
    pub http: reqwest::Client,
    pub port: u16,
}

pub type Shared = Arc<AppState>;

// ---------- errors ----------

#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        let code = match e.kind() {
            std::io::ErrorKind::NotFound => StatusCode::NOT_FOUND,
            std::io::ErrorKind::InvalidData => StatusCode::UNPROCESSABLE_ENTITY,
            std::io::ErrorKind::PermissionDenied => StatusCode::FORBIDDEN,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        ApiError(code, e.to_string())
    }
}

pub fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, msg.into())
}

pub fn not_found(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, msg.into())
}

fn no_board() -> ApiError {
    ApiError(StatusCode::CONFLICT, "no board is open — open or create one first".into())
}

pub type OpResult<T = Value> = Result<T, ApiError>;

// ---------- views ----------

// These structs are what the API returns, and they also generate the OpenAPI
// spec, so the two can't drift apart.

/// An item as returned by the API.
#[derive(Serialize, ToSchema)]
pub struct ItemOut {
    #[serde(flatten)]
    pub item: Item,
    /// Displayed height in canvas px (images only; text height depends on rendering).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    /// The text (text items only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// URL of the item's file.
    pub url: String,
}

/// The open board.
#[derive(Serialize, ToSchema)]
pub struct BoardOut {
    /// Board folder.
    pub path: String,
    pub name: String,
    /// Changes whenever anything changes; compare with `/api/sync`.
    pub rev: u64,
    pub items: Vec<ItemOut>,
}

/// A recently opened board.
#[derive(Serialize, ToSchema)]
pub struct BoardSummary {
    /// Board folder.
    pub path: String,
    pub name: Option<String>,
    /// False if the folder was moved or deleted.
    pub exists: bool,
    /// Number of items.
    pub count: usize,
    /// Up to four image files (relative paths) for a thumbnail.
    pub previews: Vec<String>,
    /// When it was last opened (Unix seconds).
    pub opened: u64,
    /// Whether this is the board that's open now.
    pub open: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SyncOut {
    /// Current revision; when it changes, reload `/api/board`.
    pub rev: u64,
    /// Whether a board is open.
    pub open: bool,
    /// Folder of the open board.
    pub path: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct OkOut {
    pub ok: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorOut {
    pub error: String,
}

pub fn item_out(s: &AppState, b: &Board, item: &Item) -> ItemOut {
    let text = (item.kind == Kind::Text).then(|| b.read_text(item));
    let url = format!("http://127.0.0.1:{}/files/{}", s.port, encode_path(&item.file));
    ItemOut { item: item.clone(), h: item.height(), text, url }
}

pub fn item_view(s: &AppState, b: &Board, item: &Item) -> Value {
    serde_json::to_value(item_out(s, b, item)).unwrap()
}

pub fn board_view(s: &AppState, b: &Board) -> Value {
    let out = BoardOut {
        path: display_path(&b.root),
        name: b.name(),
        rev: board::rev(),
        items: b.index.items.iter().map(|i| item_out(s, b, i)).collect(),
    };
    serde_json::to_value(out).unwrap()
}

fn encode_path(p: &str) -> String {
    let mut out = String::new();
    for byte in p.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn recents_view(app: &App) -> Vec<BoardSummary> {
    app.config
        .recents
        .iter()
        .map(|r| {
            let peek = board::peek(&r.path);
            BoardSummary {
                path: display_path(&r.path),
                name: r.path.file_name().map(|n| n.to_string_lossy().into_owned()),
                exists: peek.is_some(),
                count: peek.as_ref().map_or(0, |p| p.count),
                previews: peek.map(|p| p.previews).unwrap_or_default(),
                opened: r.opened,
                open: app.board.as_ref().is_some_and(|b| b.root == r.path),
            }
        })
        .collect()
}

// ---------- paths ----------

pub fn expand_path(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if let (Some(rest), Some(home)) = (raw.strip_prefix('~'), dirs::home_dir()) {
        return home.join(rest.trim_start_matches(['/', '\\']));
    }
    PathBuf::from(raw)
}

pub fn default_boards_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("Moodboards")
}

// ---------- boards ----------

pub async fn boards(s: &AppState) -> Value {
    let app = s.app.lock().await;
    json!(recents_view(&app))
}

pub async fn current(s: &AppState) -> OpResult {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    Ok(board_view(s, b))
}

pub async fn open(s: &AppState, path: &str) -> OpResult {
    let board = Board::open(&expand_path(path)).map_err(|e| bad(format!("could not open board: {e}")))?;
    let mut app = s.app.lock().await;
    app.config.touch(board.root.clone());
    let view = board_view(s, &board);
    app.board = Some(board);
    board::bump_rev();
    Ok(view)
}

/// Create a new board folder named `name` inside `parent` (default ~/Moodboards).
pub async fn create(s: &AppState, name: &str, parent: Option<&str>) -> OpResult {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(bad("Please choose a different name"));
    }
    let parent = parent.filter(|p| !p.trim().is_empty()).map(expand_path).unwrap_or_else(default_boards_dir);
    fs::create_dir_all(&parent).map_err(|e| bad(format!("Couldn't create the folder: {e}")))?;
    let mut dir = parent.join(name);
    let mut n = 2;
    while dir.exists() {
        dir = parent.join(format!("{name} {n}"));
        n += 1;
    }
    fs::create_dir(&dir).map_err(|e| bad(format!("Couldn't create the folder: {e}")))?;
    open(s, &dir.to_string_lossy()).await
}

pub async fn close(s: &AppState) {
    let mut app = s.app.lock().await;
    app.board = None;
    app.config.last = None;
    app.config.save();
    board::bump_rev();
}

/// Pick up files changed on disk and report the current revision.
pub async fn sync(s: &AppState) -> Value {
    let mut app = s.app.lock().await;
    let path = match app.board.as_mut() {
        Some(b) => {
            let _ = b.rescan();
            Some(display_path(&b.root))
        }
        None => None,
    };
    serde_json::to_value(SyncOut { rev: board::rev(), open: path.is_some(), path }).unwrap()
}

// ---------- items ----------

pub async fn item(s: &AppState, id: &str) -> OpResult {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    let item = b.index.items.iter().find(|i| i.id == id).ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(s, b, item))
}

pub async fn add_text(s: &AppState, text: &str, place: Place) -> OpResult {
    if text.trim().is_empty() {
        return Err(bad("text is empty"));
    }
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.add_text(text, place)?;
    Ok(item_view(s, b, &item))
}

pub async fn add_image(s: &AppState, bytes: &[u8], name: &str, place: Place, source: Option<String>) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.add_image(bytes, name, place, source)?;
    Ok(item_view(s, b, &item))
}

/// Download an image from a URL into the board. If the URL is a web page,
/// fall back to the page's preview image (og:image / twitter:image).
pub async fn add_image_url(s: &AppState, url: &str, place: Place) -> OpResult {
    let url = reqwest::Url::parse(url.trim()).map_err(|_| bad("that doesn't look like a URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(bad("only http(s) links are supported"));
    }
    let (mut bytes, mut final_url) = fetch(&s.http, url.clone()).await?;
    if board::sniff_image(&bytes).is_none() {
        let html = String::from_utf8_lossy(&bytes[..bytes.len().min(512 * 1024)]).into_owned();
        let preview = find_preview_image(&html).and_then(|u| final_url.join(&u).ok());
        match preview {
            Some(img_url) => (bytes, final_url) = fetch(&s.http, img_url).await?,
            None => return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "that link is not an image".into())),
        }
    }
    let name = final_url
        .path_segments()
        .and_then(|mut segs| segs.next_back().map(str::to_string))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| url.host_str().unwrap_or("image").to_string());
    add_image(s, &bytes, &name, place, Some(url.to_string())).await
}

pub async fn update(s: &AppState, id: &str, mut patch: ItemPatch, to_front: bool) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    if to_front {
        patch.z = Some(b.next_z());
    }
    let item = b.update(id, patch)?.ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(s, b, &item))
}

pub async fn delete(s: &AppState, id: &str) -> OpResult<()> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    if !b.delete(id)? {
        return Err(not_found("no such item"));
    }
    Ok(())
}

/// An image item's file, for showing it to an MCP client.
pub async fn image_file(s: &AppState, id: &str) -> OpResult<(Item, PathBuf)> {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    let item = b.index.items.iter().find(|i| i.id == id).ok_or_else(|| not_found("no such item"))?;
    if item.kind != Kind::Image {
        return Err(bad(format!("item {id} is not an image")));
    }
    let path = b.resolve(&item.file).ok_or_else(|| not_found("image file is missing"))?;
    Ok((item.clone(), path))
}

pub async fn image_ids(s: &AppState) -> OpResult<Vec<String>> {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    let mut imgs: Vec<&Item> = b.index.items.iter().filter(|i| i.kind == Kind::Image).collect();
    imgs.sort_by_key(|i| (i.y as i64, i.x as i64));
    Ok(imgs.iter().map(|i| i.id.clone()).collect())
}

// ---------- downloading ----------

async fn fetch(http: &reqwest::Client, url: reqwest::Url) -> Result<(Bytes, reqwest::Url), ApiError> {
    let fail = |e: reqwest::Error| ApiError(StatusCode::BAD_GATEWAY, format!("download failed: {e}"));
    let resp = http.get(url).send().await.map_err(fail)?.error_for_status().map_err(fail)?;
    if resp.content_length().is_some_and(|n| n as usize > MAX_UPLOAD) {
        return Err(bad("file is too large"));
    }
    let final_url = resp.url().clone();
    let bytes = resp.bytes().await.map_err(fail)?;
    Ok((bytes, final_url))
}

/// Find `<meta property="og:image" content="...">` (or twitter:image) in HTML.
fn find_preview_image(html: &str) -> Option<String> {
    let lower = html.to_lowercase();
    for key in ["og:image:secure_url", "og:image", "twitter:image"] {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(key).map(|p| p + from) {
            from = pos + key.len();
            let Some(start) = lower[..pos].rfind("<meta") else { continue };
            let Some(end) = lower[pos..].find('>').map(|e| e + pos) else { continue };
            if lower[start..pos].contains('>') {
                continue;
            }
            let tag = &html[start..end];
            let tag_lower = &lower[start..end];
            // the key must be the attribute value, not just appear in content
            if !(tag_lower.contains(&format!("\"{key}\"")) || tag_lower.contains(&format!("'{key}'"))) {
                continue;
            }
            if let Some(c) = tag_lower.find("content=") {
                let rest = &tag[c + 8..];
                let quote = rest.chars().next()?;
                let value = if quote == '"' || quote == '\'' {
                    rest[1..].split(quote).next()
                } else {
                    rest.split(|ch: char| ch.is_whitespace() || ch == '/').next()
                };
                if let Some(v) = value.filter(|v| !v.is_empty()) {
                    return Some(v.replace("&amp;", "&"));
                }
            }
        }
    }
    None
}
