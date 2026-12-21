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
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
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
pub struct BoardOut {
    /// Board folder.
    pub path: String,
    pub name: String,
    /// Changes whenever anything changes; compare with `/api/sync`.
    pub rev: u64,
    /// Every item, or with `?since=` only the new and changed ones.
    pub items: Vec<ItemOut>,
    /// Only in answer to `?since=`: the ids of items that are gone. Without
    /// this, `items` is the whole board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<String>>,
    /// Tags defined on this board.
    pub tags: Vec<Tag>,
    /// Zones: rectangles that give their tag to the items in them (see `zone_tags` on those).
    pub zones: Vec<Zone>,
    /// The board's pages, in order (at least one). Each item has a `page` id.
    pub pages: Vec<Page>,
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

pub fn item_out(s: &AppState, b: &Board, item: &Item) -> ItemOut {
    item_among(s, b, item, b.others(item).collect())
}

/// `others`: the same thing's other places, if the caller already knows them.
fn item_among(s: &AppState, b: &Board, item: &Item, others: Vec<&Item>) -> ItemOut {
    let text = (item.kind == Kind::Text).then(|| b.read_text(item));
    let _ = s;
    // Relative, so it works however the app is reached (localhost, Tailscale, …).
    let mut url = format!("/files/{}", encode_path(&item.file));
    if item.kind != Kind::Text {
        if let Some(v) = file_version(&b.root.join(&item.file)) {
            url.push_str("?v=");
            url.push_str(&v);
        }
    }
    let placement = |i: &Item| Placement { page: i.page.clone(), id: i.id.clone() };
    let original = board::oldest(item, &others).map(placement);
    let also_on = others.into_iter().map(placement).collect();
    let zone_tags = b.zone_tags(item, text.as_deref().unwrap_or_default());
    ItemOut { item: item.clone(), h: item.height(), text, zone_tags, url, generated: false, also_on, original }
}

/// A short tag that changes whenever the file does (size + modification time).
pub fn file_version(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{:x}{:x}", meta.len(), mtime % (1 << 48)))
}

/// The board as the web page gets it: each generated image's full record is
/// replaced by `generated: true` (the page loads it when it's needed). This is
/// sent again after every change, so it pays to keep it small.
pub fn slim_board(mut v: Value) -> Value {
    for it in v["items"].as_array_mut().into_iter().flatten() {
        if let Some(m) = it.as_object_mut() {
            if m.remove("generation").is_some_and(|g| !g.is_null()) {
                m.insert("generated".into(), Value::Bool(true));
            }
        }
    }
    v
}

/// What's known about when each item of the open board last changed, so that
/// pages showing it can be sent just the changes. Filled in by comparing the
/// items with how they were, so it notices every change, wherever it came from.
#[derive(Default)]
struct Changes {
    path: String,
    /// Changes before this revision aren't known.
    from: u64,
    /// Item id -> (hash of what's sent, the revision it was noticed at).
    items: HashMap<String, (u64, u64)>,
    /// Items that are gone, and since which revision.
    removed: Vec<(String, u64)>,
}

static CHANGES: LazyLock<std::sync::Mutex<Changes>> = LazyLock::new(Default::default);

impl Changes {
    fn note(&mut self, board: &Value) {
        let (path, rev) = (board["path"].as_str().unwrap_or_default(), board["rev"].as_u64().unwrap_or(0));
        if self.path != path {
            *self = Changes { path: path.into(), from: rev, ..Default::default() };
        }
        let mut before = std::mem::take(&mut self.items);
        for it in board["items"].as_array().into_iter().flatten() {
            let id = it["id"].as_str().unwrap_or_default();
            let hash = crate::thumbs::hash_bytes(it.to_string().as_bytes());
            let seen = match before.remove(id) {
                Some((h, at)) if h == hash => at,
                _ => rev,
            };
            self.items.insert(id.into(), (hash, seen));
        }
        self.removed.retain(|(id, _)| !self.items.contains_key(id));
        self.removed.extend(before.into_keys().map(|id| (id, rev)));
        if self.removed.len() > 5000 {
            (self.from, self.removed) = (rev, vec![]);
        }
    }

    /// Leave only what changed after revision `since`, if that's known.
    fn trim(&self, board: &mut Value, since: u64) {
        if since < self.from || since > board["rev"].as_u64().unwrap_or(0) {
            return;
        }
        if let Some(items) = board["items"].as_array_mut() {
            items.retain(|i| i["id"].as_str().and_then(|id| self.items.get(id)).is_none_or(|(_, at)| *at > since));
        }
        board["removed"] = json!(self.removed.iter().filter(|(_, at)| *at > since).map(|(id, _)| id).collect::<Vec<_>>());
    }
}

/// The board for the web page: slim, and only what changed after `since` if
/// that's given (and known; otherwise all of it).
pub fn page_view(s: &AppState, b: &Board, since: Option<u64>) -> Value {
    let mut v = slim_board(board_view(s, b));
    let mut changes = CHANGES.lock().unwrap();
    changes.note(&v);
    if let Some(since) = since {
        changes.trim(&mut v, since);
    }
    v
}

pub fn item_view(s: &AppState, b: &Board, item: &Item) -> Value {
    serde_json::to_value(item_out(s, b, item)).unwrap()
}

pub fn board_view(s: &AppState, b: &Board) -> Value {
    // The places of each thing, looked up once: asking the board for every item would take items² steps.
    let mut places: HashMap<&str, Vec<&Item>> = HashMap::new();
    for i in &b.index.items {
        places.entry(&i.file).or_default().push(i);
    }
    let others = |item: &Item| places[item.file.as_str()].iter().copied().filter(|i| i.id != item.id).collect();
    let out = BoardOut {
        path: display_path(&b.root),
        name: b.name(),
        rev: board::rev(),
        items: b.index.items.iter().map(|i| {
            let mut out = item_among(s, b, i, others(i));
            // (a fifth of the board; `GET /api/items/{id}` has them)
            out.item.frames = out.item.frames.filter(Vec::is_empty);
            out
        }).collect(),
        removed: None,
        tags: b.index.tags.clone(),
        zones: b.index.zones.clone(),
        pages: b.index.pages.clone(),
        jobs: b.index.generations.iter().filter(|g| g.job.is_some()).map(|g| JobOut { generation: g.clone(), progress: crate::video::progress(&g.id) }).collect(),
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

pub async fn current(s: &AppState) -> OpResult {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(no_board)?;
    Ok(board_view(s, b))
}

pub async fn current_for_page(s: &AppState, since: Option<u64>) -> OpResult {
    let app = s.app.lock().await;
    Ok(page_view(s, app.board.as_ref().ok_or_else(no_board)?, since))
}

/// Open the board called `name`.
pub async fn open(s: &Shared, name: &str) -> OpResult {
    let dir = board_dir(name)?;
    let board = Board::open(&dir).map_err(|e| bad(format!("could not open the board: {e}")))?;
    let mut app = s.app.lock().await;
    app.config.touch(&name_of(&board.root));
    crate::video::resume(s, &board);
    board::bump_rev();
    let view = board_view(s, &board);
    app.board = Some(board);
    // (its videos' keyframes, and what's not searchable yet)
    crate::frames::kick();
    crate::search::poke();
    Ok(view)
}

/// Create a new, empty board in the library and open it.
pub async fn create(s: &Shared, name: &str) -> OpResult {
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
    let mut app = s.app.lock().await;
    let path = match app.board.as_mut() {
        Some(b) => {
            // Every open page, phone and assistant asks about once a second;
            // looking through the folder once a second is enough for all of them.
            if rescan_due() {
                let _ = b.rescan();
                crate::frames::kick();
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
    Ok(item_view(s, b, item))
}

pub async fn add_text(s: &AppState, text: &str, place: Place) -> OpResult {
    if text.trim().is_empty() {
        return Err(bad("text is empty"));
    }
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.add_text(text, place).map_err(input_err)?;
    Ok(item_view(s, b, &item))
}

/// Add an image or a video, from its bytes.
pub async fn add_media(s: &AppState, bytes: &[u8], name: &str, place: Place, source: Option<String>) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.add_media(bytes, name, place, source).map_err(input_err)?;
    Ok(item_view(s, b, &item))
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
    Ok(item_view(s, b, &item))
}

pub async fn update(s: &AppState, id: &str, mut patch: ItemPatch, to_front: bool) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    if to_front {
        patch.z = Some(b.next_z());
    }
    let item = b.update(id, patch).map_err(input_err)?.ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(s, b, &item))
}

/// Show an item on one more page.
pub async fn show_on_page(s: &AppState, id: &str, place: Place) -> OpResult {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let item = b.show_on_page(id, place).map_err(input_err)?.ok_or_else(|| not_found("no such item"))?;
    Ok(item_view(s, b, &item))
}

pub async fn delete(s: &AppState, id: &str) -> OpResult<DeletedOut> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(no_board)?;
    let d = b.delete(id)?.ok_or_else(|| not_found("no such item"))?;
    let item = item_out(s, b, &d.item);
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
    Ok(item_view(s, b, &item))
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

/// The items chosen from a board (as `board_view` gives it).
pub struct Picked {
    pub page: Option<Page>,
    pub tag: Option<Tag>,
    pub items: Vec<Value>,
    /// How many were left out because of a tag marked `skip`, by tag.
    pub left_out: Vec<(Tag, usize)>,
}

/// An item's tag ids: its own, and those from zones.
pub fn tag_ids(item: &Value) -> impl Iterator<Item = &str> {
    ["tags", "zone_tags"].into_iter().flat_map(|k| item[k].as_array().into_iter().flatten()).filter_map(Value::as_str)
}

pub fn pick(board: &Value, q: &Pick) -> OpResult<Picked> {
    let tags: Vec<Tag> = serde_json::from_value(board["tags"].clone()).unwrap_or_default();
    let pages: Vec<Page> = serde_json::from_value(board["pages"].clone()).unwrap_or_default();
    let asked = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let page = asked(&q.page).map(|key| {
        pages.iter().find(|p| p.id == key).or_else(|| pages.iter().find(|p| p.name.eq_ignore_ascii_case(&key))).cloned().ok_or_else(|| {
            not_found(format!("there's no page called \"{key}\" (pages: {})", pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")))
        })
    }).transpose()?;
    let tag = asked(&q.tag).map(|key| {
        tags.iter().find(|t| t.id == key).or_else(|| tags.iter().find(|t| t.name.eq_ignore_ascii_case(&key))).cloned().ok_or_else(|| {
            not_found(format!("there's no tag called \"{key}\" (tags: {})", tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")))
        })
    }).transpose()?;
    if tag.is_some() && q.untagged {
        return Err(bad("ask for a tag or for untagged items, not both"));
    }
    let skipped: Vec<&Tag> = tags.iter().filter(|t| t.skip && !q.all && tag.as_ref().is_none_or(|a| a.id != t.id)).collect();
    let mut left_out: Vec<(Tag, usize)> = vec![];
    let items = board["items"].as_array().into_iter().flatten()
        .filter(|i| page.as_ref().is_none_or(|p| i["page"] == p.id.as_str()))
        .filter(|i| tag.as_ref().is_none_or(|t| tag_ids(i).any(|id| id == t.id)))
        .filter(|i| !q.untagged || tag_ids(i).next().is_none())
        .filter(|i| {
            let Some(t) = skipped.iter().find(|t| tag_ids(i).any(|id| id == t.id)) else { return true };
            match left_out.iter_mut().find(|(l, _)| l.id == t.id) {
                Some((_, n)) => *n += 1,
                None => left_out.push(((*t).clone(), 1)),
            }
            false
        })
        .cloned().collect();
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
                url: item.map(|i| item_out(s, b, i).url),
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
    let picked = pick(&current(s).await?, q)?;
    let mut seen = std::collections::HashSet::new();   // (something on several pages: once)
    let mut imgs: Vec<&Value> = picked.items.iter()
        .filter(|i| (i["kind"] == "image" || i["poster"].is_string()) && seen.insert(i["file"].as_str())).collect();
    let at = |i: &Value, k: &str| i[k].as_f64().unwrap_or(0.0) as i64;
    imgs.sort_by_key(|i| (at(i, "y"), at(i, "x")));
    Ok(imgs.iter().filter_map(|i| i["id"].as_str().map(str::to_string)).collect())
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
