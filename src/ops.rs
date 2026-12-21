//! Board operations shared by the REST API (`api.rs`) and MCP (`mcp.rs`).
//! Everything acts on the board that is currently open in the app.

use crate::board::{self, Board, Generation, GenerationStatus, Item, ItemPatch, Kind, Page, Place, Tag, TagColor, Zone, ZonePatch, display_path};
use crate::config::Config;
use axum::{
    Json,
    body::Bytes,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Serialize;
use utoipa::ToSchema;
use serde_json::{Value, json, value::RawValue};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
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
            std::io::ErrorKind::InvalidInput => StatusCode::BAD_REQUEST,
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

pub fn no_board() -> ApiError {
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
    /// Displayed height in canvas px (images and videos; text height depends on rendering).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    /// The text (text items only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Ids of the tags it gets from the zones it's in (besides its own, in `tags`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zone_tags: Vec<String>,
    /// URL of the item's file, relative to the server. For images and videos it ends in
    /// `?v=<version>`, which changes whenever the file does, so the file can
    /// be cached for good.
    pub url: String,
    /// In `GET /api/board` (and `/api/open`, `/api/create`, `/api/state`),
    /// generated items carry `generated: true` instead of the full
    /// `generation` record, to keep the board small. Get the record from
    /// `GET /api/items/{id}` or `GET /api/generations`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generated: bool,
    /// Where else on the board this same thing is. Everything but the place,
    /// the size and the font size is shared between them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also_on: Vec<Placement>,
    /// Set if this item is a reference: where its original is now. (Once the
    /// original is deleted, the oldest reference becomes the original.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<Placement>,
}

/// One of the places of something that's on several pages.
#[derive(Serialize, ToSchema)]
pub struct Placement {
    /// Id of the page.
    pub page: String,
    /// Id of the item there.
    pub id: String,
}

/// The open board.
#[derive(Serialize, ToSchema)]
pub struct BoardOut<'a> {
    /// Board folder.
    pub path: String,
    pub name: String,
    /// Changes whenever anything changes; compare with `/api/sync`.
    pub rev: u64,
    /// Every item, or with `?since=` only the new and changed ones. Generated
    /// items carry `generated: true` instead of their `generation` record, and
    /// videos have no `frames` (both are in `GET /api/items/{id}`).
    #[schema(value_type = Vec<ItemOut>)]
    pub items: Vec<&'a RawValue>,
    /// Only in answer to `?since=`: the ids of items that are gone. Without
    /// this, `items` is the whole board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<&'a str>>,
    /// Tags defined on this board.
    #[schema(value_type = Vec<Tag>)]
    pub tags: &'a [Tag],
    /// Zones: rectangles that give their tag to the items in them (see `zone_tags` on those).
    #[schema(value_type = Vec<Zone>)]
    pub zones: &'a [Zone],
    /// The board's pages, in order (at least one). Each item has a `page` id.
    #[schema(value_type = Vec<Page>)]
    pub pages: &'a [Page],
    /// Videos being made, and failed ones not dismissed yet (each has its place in `job`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<JobOut>,
}

/// A video that's being made (or failed), shown on the board as a placeholder.
#[derive(Serialize, ToSchema)]
pub struct JobOut {
    #[serde(flatten)]
    pub generation: Generation,
    /// How far it is, in percent (not every provider says).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<u32>,
}

/// A removed item, with where its file went (to undo with `/api/items/restore`).
#[derive(Serialize, ToSchema)]
pub struct DeletedOut {
    pub ok: bool,
    pub item: ItemOut,
    /// The file's place in the board's `.trash/` folder.
    pub trashed: Option<String>,
}

/// The board's generated images and videos.
#[derive(Serialize, ToSchema)]
pub struct GenerationsOut {
    /// Newest first.
    pub generations: Vec<GenerationOut>,
    /// Total cost of all generations, in US dollars.
    pub total_cost: f64,
    pub count: usize,
    pub failed: usize,
    /// Videos still being made.
    pub running: usize,
}

#[derive(Serialize, ToSchema)]
pub struct GenerationOut {
    #[serde(flatten)]
    pub generation: Generation,
    /// Whether the result is still on the board.
    pub on_board: bool,
    /// URL of the file (relative to the server), if it's still on the board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// For a video: URL of a still from it, once there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster_url: Option<String>,
}

/// A board in the library.
#[derive(Serialize, ToSchema)]
pub struct BoardSummary {
    /// Board name (also its folder's name in the library).
    pub name: String,
    /// Board folder.
    pub path: String,
    /// Number of items.
    pub count: usize,
    /// Up to four image files (relative paths) for a thumbnail.
    pub previews: Vec<String>,
    /// When it was last opened (Unix seconds; 0 if never).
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
    /// Version of the web UI; when it changes, open pages reload themselves.
    pub ui: &'static str,
    /// The board is being made searchable (see `/api/search` for how far it got).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub indexing: bool,
}

#[derive(Serialize, ToSchema)]
pub struct OkOut {
    pub ok: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorOut {
    pub error: String,
}

pub fn item_out(b: &Board, item: &Item) -> ItemOut {
    item_among(b, item, b.others(item).collect())
}

/// `others`: the same thing's other places, if the caller already knows them.
fn item_among(b: &Board, item: &Item, others: Vec<&Item>) -> ItemOut {
    let text = (item.kind == Kind::Text).then(|| b.read_text(item));
    let version = if item.kind == Kind::Text { None } else { b.file_version(item, true) };
    let placement = |i: &Item| Placement { page: i.page.clone(), id: i.id.clone() };
    let original = board::oldest(item, &others).map(placement);
    let also_on = others.into_iter().map(placement).collect();
    let zone_tags = b.zone_tags(item, text.as_deref().unwrap_or_default());
    let url = file_url(item, version.as_deref());
    ItemOut { item: item.clone(), h: item.height(), text: text.map(|t| t.to_string()), zone_tags, url, generated: false, also_on, original }
}

/// URL of an item's file, relative to the server (so it works however the app is
/// reached: localhost, Tailscale, …). `version`: see `Board::file_version`.
pub fn file_url(item: &Item, version: Option<&str>) -> String {
    let url = format!("/files/{}", encode_path(&item.file));
    match version {
        Some(v) if item.kind != Kind::Text => format!("{url}?v={v}"),
        _ => url,
    }
}

/// The board as the web page gets it (see `views.rs`): only what changed after `since` if
/// that's given (and known; otherwise all of it).
pub fn page_view(b: &Board, since: Option<u64>) -> String {
    crate::views::page_view(b, since)
}

/// Videos being made, and failed ones not dismissed yet.
pub fn jobs(b: &Board) -> Vec<JobOut> {
    b.index.generations.iter().filter(|g| g.job.is_some()).map(|g| JobOut { generation: g.clone(), progress: crate::video::progress(&g.id) }).collect()
}

pub fn item_view(b: &Board, item: &Item) -> Value {
    serde_json::to_value(item_out(b, item)).unwrap()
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

/// Every board in the library, most recently opened first.
pub fn boards_view(app: &App) -> Vec<BoardSummary> {
    let lib = crate::config::library();
    let mut out: Vec<BoardSummary> = fs::read_dir(lib)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let path = e.path();
            let peek = board::peek(&path);
            Some(BoardSummary {
                path: display_path(&path),
                count: peek.as_ref().map_or(0, |p| p.count),
                previews: peek.map(|p| p.previews).unwrap_or_default(),
                opened: app.config.opened.get(&name).copied().unwrap_or(0),
                open: app.board.as_ref().is_some_and(|b| b.root.file_name() == Some(e.file_name().as_os_str())),
                name,
            })
        })
        .collect();
    out.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// A board name, checked: it's used as a folder name.
fn board_name(name: &str) -> OpResult<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(bad("give the board a name"));
    }
    if name.starts_with('.') || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err(bad("a board name can't start with a dot or contain / \\ : * ? \" < > |"));
    }
    if name.chars().count() > 80 {
        return Err(bad("that name is too long (80 characters at most)"));
    }
    Ok(name.to_string())
}

/// The folder of the board called `name`, which must exist.
pub fn board_dir(name: &str) -> OpResult<PathBuf> {
    let name = board_name(name)?;
    let dir = crate::config::library().join(&name);
    if !dir.is_dir() {
        let names: Vec<String> = fs::read_dir(crate::config::library()).into_iter().flatten().flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        // Same name in another case: that's the one.
        if let Some(n) = names.iter().find(|n| n.eq_ignore_ascii_case(&name)) {
            return Ok(crate::config::library().join(n));
        }
        return Err(not_found(format!("there's no board called \"{name}\"")));
    }
    Ok(dir)
}

fn name_of(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

// ---------- paths ----------

pub fn expand_path(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if let (Some(rest), Some(home)) = (raw.strip_prefix('~'), dirs::home_dir()) {
        return home.join(rest.trim_start_matches(['/', '\\']));
    }
    PathBuf::from(raw)
}

// ---------- boards ----------

pub async fn boards(s: &AppState) -> Vec<BoardSummary> {
    let app = s.app.lock().await;
    boards_view(&app)
}

/// Something worked out from the open board.
pub async fn with_board<T>(s: &AppState, f: impl FnOnce(&Board) -> OpResult<T>) -> OpResult<T> {
    let app = s.app.lock().await;
    f(app.board.as_ref().ok_or_else(no_board)?)
}

/// Open the board called `name`.
pub async fn open(s: &Shared, name: &str) -> OpResult<()> {
    let dir = board_dir(name)?;
    let board = Board::open(&dir).map_err(|e| bad(format!("could not open the board: {e}")))?;
    let mut app = s.app.lock().await;
    app.config.touch(&name_of(&board.root));
    crate::video::resume(s, &board);
    board::bump_rev();
    // (its videos' keyframes, and what's not searchable yet)
    crate::frames::kick(&board);
    app.board = Some(board);
    crate::search::poke();
    Ok(())
}

/// Create a new, empty board in the library and open it.
pub async fn create(s: &Shared, name: &str) -> OpResult<()> {
    let name = board_name(name)?;
    let lib = crate::config::library();
    fs::create_dir_all(lib).map_err(|e| bad(format!("couldn't create the library folder {}: {e}", display_path(lib))))?;
    if board_dir(&name).is_ok() {
        return Err(bad(format!("there's already a board called \"{name}\"")));
    }
    fs::create_dir(lib.join(&name)).map_err(|e| bad(format!("couldn't create the board: {e}")))?;
    open(s, &name).await
}

/// Rename a board (its folder too).
pub async fn rename_board(s: &AppState, name: &str, to: &str) -> OpResult<BoardSummary> {
    let from = board_dir(name)?;
    let old = name_of(&from);
    let to = board_name(to)?;
    let dest = crate::config::library().join(&to);
    // (a change of case only is allowed: it's the same board)
    if to != old && board_dir(&to).is_ok_and(|d| d != from) {
        return Err(bad(format!("there's already a board called \"{to}\"")));
    }
    let mut app = s.app.lock().await;
    let was_open = app.board.as_ref().is_some_and(|b| b.root == from.canonicalize().unwrap_or(from.clone()));
    let root = from.canonicalize().ok();
    if to != old {
        fs::rename(&from, &dest).map_err(|e| bad(format!("couldn't rename the board: {e}")))?;
        app.config.board_moved(&old, Some(&to));
        if let (Some(a), Ok(b)) = (&root, dest.canonicalize()) {
            crate::video::board_moved(a, &b);
        }
        if was_open {
            app.board = Some(Board::open(&dest)?);
        }
        board::bump_rev();
    }
    Ok(boards_view(&app).into_iter().find(|b| b.name == to).ok_or_else(|| not_found("the board disappeared"))?)
}

/// Delete a board: its folder goes to the library's `.trash` folder, not erased.
pub async fn delete_board(s: &AppState, name: &str) -> OpResult<()> {
    let dir = board_dir(name)?;
    let old = name_of(&dir);
    let trash = crate::config::library().join(TRASH);
    fs::create_dir_all(&trash)?;
    let mut dest = trash.join(&old);
    let mut n = 2;
    while dest.exists() {
        dest = trash.join(format!("{old} {n}"));
        n += 1;
    }
    let mut app = s.app.lock().await;
    if app.board.as_ref().is_some_and(|b| b.root == dir.canonicalize().unwrap_or(dir.clone())) {
        app.board = None;
    }
    fs::rename(&dir, &dest).map_err(|e| bad(format!("couldn't delete the board: {e}")))?;
    app.config.board_moved(&old, None);
    board::bump_rev();
    Ok(())
}

/// Deleted boards are kept here, inside the library.
const TRASH: &str = ".trash";

pub async fn close(s: &AppState) {
    let mut app = s.app.lock().await;
    app.board = None;
    app.config.last = None;
    app.config.save();
    board::bump_rev();
}

/// Like `sync`, but if nothing has changed since revision `since`, wait (up to
/// ~25 s) and answer as soon as something does. Changes made through the API
/// or MCP arrive at once; files changed in the folder within a second.
pub async fn sync_wait(s: &AppState, since: u64) -> Value {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(25);
    loop {
        let out = sync(s).await;
        if out["rev"].as_u64() != Some(since) || tokio::time::Instant::now() >= deadline {
            return out;
        }
        board::changed(since, std::time::Duration::from_secs(1)).await;
    }
}

/// Pick up files changed on disk and report the current revision.
pub async fn sync(s: &AppState) -> Value {
    // Every open page, phone and assistant asks about once a second;
    // looking through the folder once a second is enough for all of them.
    // (Its folders are listed without holding the board: that's what takes a while.)
    let root = match s.app.lock().await.board.as_mut() {
        Some(b) if rescan_due() => b.move_dropped().ok().map(|_| b.root.clone()),
        _ => None,
    };
    let listing = match root {
        Some(root) => tokio::task::spawn_blocking(move || (board::Listing::of(&root), root)).await.ok(),
        None => None,
    };
    let mut app = s.app.lock().await;
    let path = match app.board.as_mut() {
        Some(b) => {
            if let Some((listing, _)) = listing.filter(|l| l.1 == b.root) {
                let _ = b.apply(listing);
                crate::frames::kick(b);
                crate::search::kick();
            }
            Some(display_path(&b.root))
        }
        None => None,
    };
    serde_json::to_value(SyncOut { rev: board::rev(), open: path.is_some(), path, ui: crate::UI_VERSION.as_str(), indexing: crate::search::indexing() }).unwrap()
}

// ---------- items ----------

pub async fn item(s: &AppState, id: &str) -> OpResult {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    let item = b.index.items.iter().find(|i| i.id == id).ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(b, item))
}

pub async fn add_text(s: &AppState, text: &str, place: Place) -> OpResult {
    if text.trim().is_empty() {
        return Err(bad("text is empty"));
    }
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.add_text(text, place).map_err(input_err)?;
    Ok(item_view(b, &item))
}

/// Add an image or a video, from its bytes.
pub async fn add_media(s: &AppState, bytes: &[u8], name: &str, place: Place, source: Option<String>) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.add_media(bytes, name, place, source).map_err(input_err)?;
    Ok(item_view(b, &item))
}

/// Download an image or video from a URL into the board. If the URL is a web page,
/// fall back to the page's preview image (og:image / twitter:image).
pub async fn add_image_url(s: &AppState, url: &str, place: Place) -> OpResult {
    let url = reqwest::Url::parse(url.trim()).map_err(|_| bad("that doesn't look like a URL"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(bad("only http(s) links are supported"));
    }
    let (mut bytes, mut final_url) = fetch(&s.http, url.clone()).await?;
    if board::sniff_image(&bytes).is_none() && crate::probe::sniff_video(&bytes).is_none() {
        let html = String::from_utf8_lossy(&bytes[..bytes.len().min(512 * 1024)]).into_owned();
        let preview = find_preview_image(&html).and_then(|u| final_url.join(&u).ok());
        match preview {
            Some(img_url) => (bytes, final_url) = fetch(&s.http, img_url).await?,
            None => return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "that link is not an image or a video".into())),
        }
    }
    let name = final_url
        .path_segments()
        .and_then(|mut segs| segs.next_back().map(str::to_string))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| url.host_str().unwrap_or("image").to_string());
    add_media(s, &bytes, &name, place, Some(url.to_string())).await
}

/// Keep a still of a video (the browser makes it, as the server can't decode videos).
pub async fn set_poster(s: &AppState, id: &str, jpeg: &[u8]) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.set_poster(id, jpeg).map_err(input_err)?.ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(b, &item))
}

pub async fn update(s: &AppState, id: &str, mut patch: ItemPatch, to_front: bool) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    if to_front {
        patch.z = Some(b.next_z());
    }
    let item = b.update(id, patch).map_err(input_err)?.ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(b, &item))
}

/// Show an item on one more page.
pub async fn show_on_page(s: &AppState, id: &str, place: Place) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.show_on_page(id, place).map_err(input_err)?.ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(b, &item))
}

pub async fn delete(s: &AppState, id: &str) -> OpResult<DeletedOut> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let d = b.delete(id)?.ok_or_else(|| not_found("no such item"))?;
    let item = item_out(b, &d.item);
    Ok(DeletedOut { ok: true, item, trashed: d.trashed })
}

/// Put back a removed item (undo).
pub async fn restore(s: &AppState, item: Item, trashed: Option<&str>) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.restore(item, trashed).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => not_found(e.to_string()),
        std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::InvalidInput => bad(e.to_string()),
        _ => e.into(),
    })?;
    Ok(item_view(b, &item))
}

/// Turn "bad input" io errors (e.g. an unknown page) into 400s.
fn input_err(e: std::io::Error) -> ApiError {
    match e.kind() {
        std::io::ErrorKind::InvalidInput | std::io::ErrorKind::AlreadyExists => bad(e.to_string()),
        std::io::ErrorKind::InvalidData => ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()),
        _ => e.into(),
    }
}

// ---------- pages ----------

pub async fn add_page(s: &AppState, name: &str) -> OpResult<Page> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    b.add_page(name).map_err(input_err)
}

/// Rename a page (found by id or name).
pub async fn rename_page(s: &AppState, page: &str, name: &str) -> OpResult<Page> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let id = b.find_page(page).map(|p| p.id.clone()).ok_or_else(|| not_found("no such page"))?;
    b.rename_page(&id, name).map_err(input_err)?.ok_or_else(|| not_found("no such page"))
}

/// Delete a page (found by id or name) and its items. Returns how many items went with it.
pub async fn delete_page(s: &AppState, page: &str) -> OpResult<usize> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let id = b.find_page(page).map(|p| p.id.clone()).ok_or_else(|| not_found("no such page"))?;
    b.delete_page(&id).map_err(input_err)?.ok_or_else(|| not_found("no such page"))
}

// ---------- tags ----------

pub async fn add_tag(s: &AppState, name: &str, color: Option<TagColor>) -> OpResult<Tag> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    b.add_tag(name, color).map_err(|e| bad(e.to_string()))
}

pub async fn update_tag(s: &AppState, id: &str, name: Option<&str>, color: Option<TagColor>, skip: Option<bool>) -> OpResult<Tag> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let id = &b.find_tag(id).map(|t| t.id.clone()).ok_or_else(|| not_found("no such tag"))?;
    b.update_tag(id, name, color, skip)?.ok_or_else(|| not_found("no such tag"))
}

pub async fn delete_tag(s: &AppState, id: &str) -> OpResult<()> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    if !b.delete_tag(id)? {
        return Err(not_found("no such tag"));
    }
    Ok(())
}

// ---------- zones ----------

pub async fn add_zone(s: &AppState, tag: &str, page: Option<&str>, at: [f64; 4], id: Option<String>) -> OpResult<Zone> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    b.add_zone(tag, page, at, id).map_err(input_err)
}

pub async fn update_zone(s: &AppState, id: &str, patch: ZonePatch) -> OpResult<Zone> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    b.update_zone(id, patch).map_err(input_err)?.ok_or_else(|| not_found("no such zone"))
}

pub async fn delete_zone(s: &AppState, id: &str) -> OpResult<()> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    if !b.delete_zone(id)? {
        return Err(not_found("no such zone"));
    }
    Ok(())
}

// ---------- choosing items ----------

/// Which items to list.
#[derive(serde::Deserialize, Default, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Pick {
    /// Only on this page (id or name).
    pub page: Option<String>,
    /// Only with this tag (name or id), whether it's their own or from a zone they're in.
    pub tag: Option<String>,
    /// Only those without any tag, so outside every zone.
    #[serde(default)]
    pub untagged: bool,
    /// Also those with a tag marked `skip`. Otherwise they're left out, unless
    /// that tag is the one asked for.
    #[serde(default)]
    pub all: bool,
}

/// The items chosen from a board.
pub struct Picked<'a> {
    pub page: Option<Page>,
    pub tag: Option<Tag>,
    pub items: Vec<&'a Item>,
    /// How many were left out because of a tag marked `skip`, by tag.
    pub left_out: Vec<(Tag, usize)>,
}

pub fn pick<'a>(b: &'a Board, q: &Pick) -> OpResult<Picked<'a>> {
    let asked = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let names = |n: &mut dyn Iterator<Item = &str>| n.collect::<Vec<_>>().join(", ");
    let page = asked(&q.page).map(|key| b.find_page(&key).cloned().ok_or_else(|| {
        not_found(format!("there's no page called \"{key}\" (pages: {})", names(&mut b.index.pages.iter().map(|p| p.name.as_str()))))
    })).transpose()?;
    let tag = asked(&q.tag).map(|key| b.find_tag(&key).cloned().ok_or_else(|| {
        not_found(format!("there's no tag called \"{key}\" (tags: {})", names(&mut b.index.tags.iter().map(|t| t.name.as_str()))))
    })).transpose()?;
    if tag.is_some() && q.untagged {
        return Err(bad("ask for a tag or for untagged items, not both"));
    }
    let skipped: Vec<&Tag> = b.index.tags.iter().filter(|t| t.skip && !q.all && tag.as_ref().is_none_or(|a| a.id != t.id)).collect();
    let mut left_out: Vec<(Tag, usize)> = vec![];
    let mut items = vec![];
    for i in b.index.items.iter().filter(|i| page.as_ref().is_none_or(|p| i.page == p.id)) {
        // Its tags: its own, and those from zones.
        let mut ids: Vec<String> = i.tags.clone();
        ids.extend(b.zone_tags(i, &b.text_of(i)));
        let has = |t: &Tag| ids.contains(&t.id);
        if tag.as_ref().is_some_and(|t| !has(t)) || (q.untagged && !ids.is_empty()) {
            continue;
        }
        if let Some(t) = skipped.iter().find(|t| has(t)) {
            match left_out.iter_mut().find(|(l, _)| l.id == t.id) {
                Some((_, n)) => *n += 1,
                None => left_out.push(((*t).clone(), 1)),
            }
            continue;
        }
        items.push(i);
    }
    Ok(Picked { page, tag, items, left_out })
}

/// Tag ids for tag names, creating tags that don't exist yet (for MCP).
pub async fn tag_ids_for(s: &AppState, names: &[String]) -> OpResult<Vec<String>> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let mut ids = vec![];
    for n in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
        ids.push(b.add_tag(n, None)?.id);
    }
    Ok(ids)
}

/// The open board's pages (empty if none is open).
pub async fn pages(s: &AppState) -> Vec<Page> {
    let app = s.app.lock().await;
    app.board.as_ref().map(|b| b.index.pages.clone()).unwrap_or_default()
}

/// The open board's tags (empty if none is open).
pub async fn tags(s: &AppState) -> Vec<Tag> {
    let app = s.app.lock().await;
    app.board.as_ref().map(|b| b.index.tags.clone()).unwrap_or_default()
}

// ---------- generations ----------

pub async fn generations(s: &AppState) -> OpResult<GenerationsOut> {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    let gens = &b.index.generations;
    let out = gens
        .iter()
        .rev()
        .map(|g| {
            let item = g.item.as_ref().and_then(|id| b.index.items.iter().find(|i| &i.id == id));
            GenerationOut {
                generation: g.clone(),
                on_board: item.is_some(),
                url: item.map(|i| item_out(b, i).url),
                poster_url: item.and_then(|i| i.poster.as_ref()).map(|p| format!("/files/{}", encode_path(p))),
            }
        })
        .collect();
    Ok(GenerationsOut {
        generations: out,
        total_cost: gens.iter().filter_map(|g| g.cost).sum(),
        count: gens.len(),
        failed: gens.iter().filter(|g| g.status == GenerationStatus::Failed).count(),
        running: gens.iter().filter(|g| g.status == GenerationStatus::Running).count(),
    })
}

/// An image item's file, or a still from a video, for showing it to an MCP client.
pub async fn image_file(s: &AppState, id: &str) -> OpResult<(Item, PathBuf)> {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    let item = b.index.items.iter().find(|i| i.id == id).ok_or_else(|| not_found("no such item"))?;
    let file = match item.kind {
        Kind::Image => &item.file,
        Kind::Video => item.poster.as_ref().ok_or_else(|| {
            bad(if item.frames.is_none() {
                "a video with no still to show yet: its keyframes are still being taken, try again in a minute"
            } else {
                "a video with no still to show yet (one is made when the board is open in a browser)"
            })
        })?,
        Kind::Text => return Err(bad(format!("item {id} is not an image"))),
    };
    let path = b.resolve(file).ok_or_else(|| not_found("image file is missing"))?;
    Ok((item.clone(), path))
}

/// A video's keyframes, as (seconds, file): at most `max`, spread evenly.
pub async fn keyframe_files(s: &AppState, item: &Item, max: usize) -> Vec<(f64, PathBuf)> {
    let app = s.app.lock().await;
    let (Some(b), Some(frames)) = (app.board.as_ref(), item.frames.as_ref()) else { return vec![] };
    let n = frames.len();
    // (the first and the last among them)
    let chosen: Vec<_> = if n <= max { frames.iter().collect() } else { (0..max).map(|k| &frames[k * (n - 1) / (max - 1).max(1)]).collect() };
    chosen.into_iter().filter_map(|f| Some((f.t, b.resolve(&f.file)?))).collect()
}

/// Ids of what can be looked at among the chosen items, top to bottom.
pub async fn image_ids(s: &AppState, q: &Pick) -> OpResult<Vec<String>> {
    let app = s.app.lock().await;
    let picked = pick(app.board.as_ref().ok_or_else(no_board)?, q)?;
    let mut seen = std::collections::HashSet::new();   // (something on several pages: once)
    let mut imgs: Vec<&Item> = picked.items.into_iter()
        .filter(|i| (i.kind == Kind::Image || i.poster.is_some()) && seen.insert(&i.file)).collect();
    imgs.sort_by_key(|i| (i.y as i64, i.x as i64));
    Ok(imgs.iter().map(|i| i.id.clone()).collect())
}

// ---------- downloading ----------

pub async fn fetch(http: &reqwest::Client, url: reqwest::Url) -> Result<(Bytes, reqwest::Url), ApiError> {
    let fail = |e: reqwest::Error| ApiError(StatusCode::BAD_GATEWAY, format!("download failed: {e}"));
    // (longer than usual: it may be a video)
    let resp = http.get(url).timeout(std::time::Duration::from_secs(300)).send().await.map_err(fail)?.error_for_status().map_err(fail)?;
    if resp.content_length().is_some_and(|n| n as usize > MAX_UPLOAD) {
        return Err(bad("file is too large"));
    }
    let final_url = resp.url().clone();
    let bytes = resp.bytes().await.map_err(fail)?;
    Ok((bytes, final_url))
}

/// Find `<meta property="og:image" content="...">` (or twitter:image) in HTML.
pub fn find_preview_image(html: &str) -> Option<String> {
    // (ASCII only: the same length, so the places found in it are places in `html`)
    let lower = html.to_ascii_lowercase();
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
                let Some(quote) = rest.chars().next() else { continue };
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

/// Whether the folder hasn't been looked through in the last ~second (see `sync`).
fn rescan_due() -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    let now = Instant::now();
    if last.is_some_and(|t| now.duration_since(t) < Duration::from_millis(900)) {
        return false;
    }
    *last = Some(now);
    true
}
