//! REST API.
//! See /openapi.json for the full list of endpoints.

use crate::board::{self, Board, ItemPatch, Place, display_path};
use crate::ops::{self, ApiError, BoardOut, BoardSummary, ErrorOut, ItemOut, OkOut, Shared, SyncOut, bad, expand_path, not_found};
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

type ApiResult<T = Json<Value>> = Result<T, ApiError>;

// ---------- app state & boards ----------

/// Everything the web UI needs on load.
pub async fn state(State(s): State<Shared>) -> ApiResult {
    let app = s.app.lock().await;
    Ok(Json(json!({
        "board": app.board.as_ref().map(|b| ops::board_view(&s, b)),
        "recents": ops::recents_view(&app),
        "home": dirs::home_dir().map(|h| display_path(&h)),
        "boards_dir": display_path(&ops::default_boards_dir()),
        "rev": board::rev(),
    })))
}

/// List recent boards
#[utoipa::path(get, path = "/api/boards", tag = "boards",
    responses((status = 200, description = "Recently opened boards, most recent first", body = Vec<BoardSummary>)))]
pub async fn boards(State(s): State<Shared>) -> ApiResult {
    Ok(Json(ops::boards(&s).await))
}

/// Get the open board
///
/// The board that's open in the app, with all of its items.
#[utoipa::path(get, path = "/api/board", tag = "boards",
    responses(
        (status = 200, description = "The open board", body = BoardOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn current_board(State(s): State<Shared>) -> ApiResult {
    Ok(Json(ops::current(&s).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct PathBody {
    /// Folder path. `~` means the home folder.
    path: String,
}

/// Open a board
///
/// Opens a board folder; the app's window switches to it. A folder that isn't
/// a board yet becomes one (`moodboard.json`, `images/` and `texts/` are added).
#[utoipa::path(post, path = "/api/open", tag = "boards", request_body = PathBody,
    responses(
        (status = 200, description = "The board, now open", body = BoardOut),
        (status = 400, description = "The folder can't be opened", body = ErrorOut),
    ))]
pub async fn open_board(State(s): State<Shared>, Json(b): Json<PathBody>) -> ApiResult {
    Ok(Json(ops::open(&s, &b.path).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct CreateBody {
    /// Board name, also used as its folder name.
    name: String,
    /// Folder to create the board in. Defaults to `~/Moodboards`.
    parent: Option<String>,
}

/// Create a board
///
/// Creates a new, empty board folder and opens it. If the name is taken,
/// a number is added ("Name 2").
#[utoipa::path(post, path = "/api/create", tag = "boards", request_body = CreateBody,
    responses(
        (status = 200, description = "The new board, now open", body = BoardOut),
        (status = 400, description = "Invalid name, or the folder can't be created", body = ErrorOut),
    ))]
pub async fn create_board(State(s): State<Shared>, Json(b): Json<CreateBody>) -> ApiResult {
    Ok(Json(ops::create(&s, &b.name, b.parent.as_deref()).await?))
}

/// Close the open board
#[utoipa::path(post, path = "/api/close", tag = "boards", responses((status = 200, description = "The board was closed", body = OkOut)))]
pub async fn close_board(State(s): State<Shared>) -> ApiResult {
    ops::close(&s).await;
    Ok(Json(json!({ "ok": true })))
}

/// Check for changes
///
/// Picks up files added to or removed from the board folder, and returns the
/// current revision. Poll this and reload `/api/board` when `rev` changes.
#[utoipa::path(post, path = "/api/sync", tag = "boards", responses((status = 200, description = "Current revision", body = SyncOut)))]
pub async fn sync(State(s): State<Shared>) -> ApiResult {
    Ok(Json(ops::sync(&s).await))
}

pub async fn forget_recent(State(s): State<Shared>, Json(b): Json<PathBody>) -> ApiResult {
    let mut app = s.app.lock().await;
    let path = PathBuf::from(&b.path);
    let canonical = path.canonicalize().unwrap_or(path.clone());
    app.config.forget(&path);
    app.config.forget(&canonical);
    Ok(Json(json!({ "ok": true })))
}

// ---------- folder browsing (for the UI's folder picker) ----------

#[derive(Deserialize)]
pub struct BrowseQuery {
    path: Option<String>,
}

pub async fn browse(Query(q): Query<BrowseQuery>) -> ApiResult {
    let mut requested = match q.path.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => expand_path(p),
        _ => dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")),
    };
    // Fall back to the nearest folder that exists (e.g. ~/Moodboards before it's created).
    while !requested.is_dir() {
        match requested.parent() {
            Some(p) if p != requested => requested = p.to_path_buf(),
            _ => break,
        }
    }
    let dir = requested.canonicalize().map_err(|e| bad(format!("{}: {e}", requested.display())))?;
    if !dir.is_dir() {
        return Err(bad(format!("{} is not a folder", display_path(&dir))));
    }
    let mut dirs: Vec<Value> = fs::read_dir(&dir)?
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            (path.is_dir() && !name.starts_with('.'))
                .then(|| json!({ "name": name, "path": display_path(&path), "board": Board::is_board(&path) }))
        })
        .collect();
    dirs.sort_by_key(|d| d["name"].as_str().unwrap_or("").to_lowercase());
    Ok(Json(json!({
        "path": display_path(&dir),
        "parent": dir.parent().map(display_path),
        "board": Board::is_board(&dir),
        "dirs": dirs,
    })))
}

#[derive(Deserialize)]
pub struct MkdirBody {
    parent: String,
    name: String,
}

pub async fn mkdir(Json(b): Json<MkdirBody>) -> ApiResult {
    let name = b.name.trim();
    if name.is_empty() || name.contains(['/', '\\']) || name == "." || name == ".." {
        return Err(bad("invalid folder name"));
    }
    let path = expand_path(&b.parent).join(name);
    fs::create_dir(&path).map_err(|e| bad(format!("could not create folder: {e}")))?;
    Ok(Json(json!({ "path": display_path(&path) })))
}

// ---------- items ----------

/// Get an item
#[utoipa::path(get, path = "/api/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    responses(
        (status = 200, description = "The item", body = ItemOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn get_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult {
    Ok(Json(ops::item(&s, &id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct TextBody {
    /// The text: a word, phrase or note. Saved as a .md file.
    text: String,
    #[serde(flatten)]
    place: Place,
}

/// Add text
#[utoipa::path(post, path = "/api/texts", tag = "items", request_body = TextBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Empty text", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn add_text(State(s): State<Shared>, Json(b): Json<TextBody>) -> ApiResult {
    Ok(Json(ops::add_text(&s, &b.text, b.place).await?))
}

/// Query parameters for a raw image upload. (Spelled out rather than
/// flattening `Place`, which doesn't work with query strings.)
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ImageQuery {
    /// File name hint, e.g. `photo.jpg`.
    name: Option<String>,
    /// Left edge, in canvas px. Leave out x and y to auto-place.
    x: Option<f64>,
    /// Top edge, in canvas px.
    y: Option<f64>,
    /// Width, in canvas px (default 300).
    w: Option<f64>,
    /// Caption shown under the image.
    caption: Option<String>,
}

/// Raw file bytes.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[allow(dead_code)]
pub struct FileBytes(Vec<u8>);

/// Upload an image
///
/// Send the image file as the request body. The format (PNG, JPEG, GIF, WebP,
/// AVIF, BMP, ICO or SVG) is detected from the bytes.
#[utoipa::path(post, path = "/api/images", tag = "items", params(ImageQuery),
    request_body(content = FileBytes, content_type = "application/octet-stream", description = "Image file"),
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 422, description = "Not a supported image", body = ErrorOut),
    ))]
pub async fn upload_image(State(s): State<Shared>, Query(q): Query<ImageQuery>, body: Bytes) -> ApiResult {
    let place = Place { x: q.x, y: q.y, w: q.w, font: None, caption: q.caption };
    Ok(Json(ops::add_image(&s, &body, q.name.as_deref().unwrap_or("image"), place, None).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct UrlBody {
    /// Link to an image, or to a web page (its preview image is used).
    url: String,
    #[serde(flatten)]
    place: Place,
}

/// Add an image from a link
///
/// Downloads the image into the board folder. For a link to a web page, the
/// page's preview image (og:image) is used.
#[utoipa::path(post, path = "/api/images/url", tag = "items", request_body = UrlBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Not a valid http(s) link", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 422, description = "No image found at the link", body = ErrorOut),
        (status = 502, description = "Download failed", body = ErrorOut),
    ))]
pub async fn image_from_url(State(s): State<Shared>, Json(b): Json<UrlBody>) -> ApiResult {
    Ok(Json(ops::add_image_url(&s, &b.url, b.place).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct PatchBody {
    #[serde(flatten)]
    patch: ItemPatch,
    /// Put the item on top of everything else.
    #[serde(default)]
    front: bool,
}

/// Update an item
///
/// Move, resize or edit an item. Only the fields given are changed.
#[utoipa::path(patch, path = "/api/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    request_body = PatchBody,
    responses(
        (status = 200, description = "The updated item", body = ItemOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn update_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<PatchBody>) -> ApiResult {
    Ok(Json(ops::update(&s, &id, b.patch, b.front).await?))
}

/// Delete an item
///
/// Removes the item from the board. Its file is moved to the board's `.trash`
/// folder, not erased.
#[utoipa::path(delete, path = "/api/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    responses(
        (status = 200, description = "The item was removed", body = OkOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn delete_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult {
    ops::delete(&s, &id).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------- files ----------

/// Get a file
///
/// A file from the open board's folder, e.g. an item's image (see the item's
/// `url`).
#[utoipa::path(get, path = "/files/{path}", tag = "files",
    params(("path" = String, Path, description = "Path inside the board folder, e.g. `images/photo.jpg`")),
    responses(
        (status = 200, description = "The file", content_type = "application/octet-stream", body = FileBytes),
        (status = 404, description = "No such file, or no board is open", body = ErrorOut),
    ))]
pub async fn board_file(State(s): State<Shared>, UrlPath(rel): UrlPath<String>) -> Result<Response, ApiError> {
    let path = {
        let app = s.app.lock().await;
        let b = app.board.as_ref().ok_or_else(|| not_found("no board is open"))?;
        b.resolve(&rel).ok_or_else(|| not_found("not found"))?
    };
    serve_file(&path).await
}

#[derive(Deserialize)]
pub struct PreviewQuery {
    board: String,
    file: String,
}

/// Serve an image from a recent (not necessarily open) board, for home-screen thumbnails.
pub async fn preview_file(State(s): State<Shared>, Query(q): Query<PreviewQuery>) -> Result<Response, ApiError> {
    let path = {
        let app = s.app.lock().await;
        let root = PathBuf::from(&q.board);
        let known = app.config.recents.iter().any(|r| display_path(&r.path) == q.board || r.path == root);
        if !known {
            return Err(not_found("not found"));
        }
        board::resolve_in(&root, &q.file).ok_or_else(|| not_found("not found"))?
    };
    serve_file(&path).await
}

async fn serve_file(path: &std::path::Path) -> Result<Response, ApiError> {
    let bytes = tokio::fs::read(path).await?;
    let mut resp = bytes.into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(board::mime_for(path)));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    // Downloaded SVGs could contain scripts; never let them run in our origin.
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'; img-src data:; style-src 'unsafe-inline'"),
    );
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    Ok(resp)
}

pub async fn not_found_api() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "no such endpoint" })))
}
