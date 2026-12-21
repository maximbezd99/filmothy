//! REST API.
//! See /openapi.json for the full list of endpoints.

use crate::board::{self, ItemPatch, Place, Zone, ZonePatch, display_path};
use crate::board::{Item, Page, Tag, TagColor};
use crate::ops::{self, ApiError, BoardOut, BoardSummary, DeletedOut, ErrorOut, GenerationsOut, ItemOut, OkOut, Shared, SyncOut, not_found};
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use serde_json::{Value, json};


type ApiResult<T = Json<Value>> = Result<T, ApiError>;

// ---------- app state & boards ----------

/// Everything the web UI needs on load.
pub async fn state(State(s): State<Shared>) -> Response {
    let app = s.app.lock().await;
    let rest = json!({
        "boards": ops::boards_view(&app),
        "home": dirs::home_dir().map(|h| display_path(&h)),
        "library": display_path(crate::config::library()),
        "rev": board::rev(),
    });
    let board = app.board.as_ref().map_or_else(|| "null".into(), |b| ops::page_view(b, None));
    raw_json(format!(r#"{{"board":{board},{}"#, &rest.to_string()[1..]))
}

/// JSON that's written already.
fn raw_json(json: String) -> Response {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], json).into_response()
}

/// The open board as the web page gets it (see `ops::page_view`).
async fn page_view(s: &Shared, since: Option<u64>) -> Result<Response, ApiError> {
    let app = s.app.lock().await;
    Ok(raw_json(ops::page_view(app.board.as_ref().ok_or_else(ops::no_board)?, since)))
}

/// List boards
///
/// Every board in the library, most recently opened first.
#[utoipa::path(get, path = "/api/boards", tag = "boards",
    responses((status = 200, description = "Boards, most recently opened first", body = Vec<BoardSummary>)))]
pub async fn boards(State(s): State<Shared>) -> ApiResult<Json<Vec<BoardSummary>>> {
    Ok(Json(ops::boards(&s).await))
}

/// Get the open board
///
/// The board that's open in the app, with all of its items. To keep up with
/// it, pass the `rev` you have as `since`: if that's recent enough, `items` has
/// only the new and changed items, and `removed` the ids of those that are gone.
#[utoipa::path(get, path = "/api/board", tag = "boards", params(BoardQuery),
    responses(
        (status = 200, description = "The open board", body = BoardOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn current_board(State(s): State<Shared>, Query(q): Query<BoardQuery>) -> Result<Response, ApiError> {
    page_view(&s, q.since).await
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BoardQuery {
    /// The `rev` of the board you already have: get only what changed after it.
    since: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct NameBody {
    /// Board name.
    name: String,
}

/// Open a board
///
/// Opens a board by name; the app's window switches to it.
#[utoipa::path(post, path = "/api/open", tag = "boards", request_body = NameBody,
    responses(
        (status = 200, description = "The board, now open", body = BoardOut),
        (status = 404, description = "There's no board with that name", body = ErrorOut),
    ))]
pub async fn open_board(State(s): State<Shared>, Json(b): Json<NameBody>) -> Result<Response, ApiError> {
    ops::open(&s, &b.name).await?;
    page_view(&s, None).await
}

/// Create a board
///
/// Creates a new, empty board in the library and opens it.
#[utoipa::path(post, path = "/api/create", tag = "boards", request_body = NameBody,
    responses(
        (status = 200, description = "The new board, now open", body = BoardOut),
        (status = 400, description = "Invalid name, or a board with that name exists", body = ErrorOut),
    ))]
pub async fn create_board(State(s): State<Shared>, Json(b): Json<NameBody>) -> Result<Response, ApiError> {
    ops::create(&s, &b.name).await?;
    page_view(&s, None).await
}

/// Rename a board
#[utoipa::path(patch, path = "/api/boards/{name}", tag = "boards", request_body = NameBody,
    params(("name" = String, Path, description = "Current board name")),
    responses(
        (status = 200, description = "The board, renamed", body = BoardSummary),
        (status = 400, description = "Invalid name, or a board with that name exists", body = ErrorOut),
        (status = 404, description = "There's no board with that name", body = ErrorOut),
    ))]
pub async fn rename_board(State(s): State<Shared>, UrlPath(name): UrlPath<String>, Json(b): Json<NameBody>) -> ApiResult<Json<BoardSummary>> {
    Ok(Json(ops::rename_board(&s, &name, &b.name).await?))
}

/// Delete a board
///
/// The board's folder is moved to the library's `.trash` folder, not erased.
/// If it was open, it's closed.
#[utoipa::path(delete, path = "/api/boards/{name}", tag = "boards",
    params(("name" = String, Path, description = "Board name")),
    responses(
        (status = 200, description = "The board was deleted", body = OkOut),
        (status = 404, description = "There's no board with that name", body = ErrorOut),
    ))]
pub async fn delete_board(State(s): State<Shared>, UrlPath(name): UrlPath<String>) -> ApiResult {
    ops::delete_board(&s, &name).await?;
    Ok(Json(json!({ "ok": true })))
}

/// Close the open board
#[utoipa::path(post, path = "/api/close", tag = "boards", responses((status = 200, description = "The board was closed", body = OkOut)))]
pub async fn close_board(State(s): State<Shared>) -> ApiResult {
    ops::close(&s).await;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SyncQuery {
    /// The revision you already have. If nothing has changed since, the request
    /// waits (up to ~25 s) and returns as soon as something changes.
    wait: Option<u64>,
}

/// Check for changes
///
/// Picks up files added to or removed from the board folder, and returns the
/// current revision. When `rev` changes, get what changed with `/api/board?since=`. Pass `wait` with
/// the last revision you saw to be told about the next change right away
/// (long polling).
#[utoipa::path(post, path = "/api/sync", tag = "boards", params(SyncQuery),
    responses((status = 200, description = "Current revision", body = SyncOut)))]
pub async fn sync(State(s): State<Shared>, Query(q): Query<SyncQuery>) -> ApiResult {
    Ok(Json(match q.wait {
        Some(since) => ops::sync_wait(&s, since).await,
        None => ops::sync(&s).await,
    }))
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

/// Some of a board's items.
#[derive(Serialize, ToSchema)]
pub struct ItemsOut {
    pub items: Vec<ItemOut>,
    /// How many more there are with a tag that's to be skipped (see `all`).
    pub left_out: usize,
}

/// List items, by page or tag
///
/// Items with a tag marked `skip` are left out, unless that's the tag asked
/// for, or `all=true`. (`GET /api/board` always has every item.)
#[utoipa::path(get, path = "/api/items", tag = "items", params(ops::Pick),
    responses(
        (status = 200, description = "The items", body = ItemsOut),
        (status = 404, description = "No such page or tag", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn list_items(State(s): State<Shared>, Query(q): Query<ops::Pick>) -> Result<Response, ApiError> {
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(ops::no_board)?;
    let found = ops::pick(b, &q)?;
    let items = crate::views::page_items(b, found.items.iter().map(|i| i.id.as_str()));
    Ok(raw_json(format!(r#"{{"items":[{items}],"left_out":{}}}"#, found.left_out.iter().map(|l| l.1).sum::<usize>())))
}

#[derive(Deserialize, IntoParams)]
pub struct SearchQuery {
    /// What to look for, in words: what a picture shows, what happens in a
    /// video, what a text is about. Leave it out to see how much of the board
    /// can be searched yet.
    q: Option<String>,
    /// How many of each, pictures and texts (default 20, at most 200).
    limit: Option<usize>,
    /// Only items on this page (name or id).
    page: Option<String>,
}

/// Search the open board
///
/// Items closest to what's asked, best first: images by what they show,
/// videos by their keyframes (with the moment that matches), texts by what
/// they say. Pictures (images and videos) and texts come as two lists, each
/// ranked on its own: their scores can't be compared. Needs an OpenRouter key: the board's pictures and texts are made
/// searchable in the background with Gemini Embedding 2 (about $0.12 per
/// thousand pictures, once).
#[utoipa::path(get, path = "/api/search", tag = "items", params(SearchQuery),
    responses(
        (status = 200, description = "The items found", body = crate::search::SearchOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 428, description = "No OpenRouter key yet", body = ErrorOut),
    ))]
pub async fn search(State(s): State<Shared>, Query(q): Query<SearchQuery>) -> ApiResult<Json<crate::search::SearchOut>> {
    Ok(Json(crate::search::search(&s, q.q.as_deref().unwrap_or(""), q.limit.unwrap_or(20), q.page.as_deref()).await?))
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

/// Query parameters for a raw upload. (Spelled out rather than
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
    /// Width, in canvas px (default 300, videos 400).
    w: Option<f64>,
    /// Caption shown under it.
    caption: Option<String>,
    /// Page to add it to (id or name). Default: the first page.
    page: Option<String>,
    /// Put it in a free spot in this zone (its tag's name, or a zone's id), instead of giving x and y.
    zone: Option<String>,
}

/// Raw file bytes.
#[derive(ToSchema)]
#[schema(value_type = String, format = Binary)]
#[allow(dead_code)]
pub struct FileBytes(Vec<u8>);

/// Upload an image or video
///
/// Send the file as the request body. The format (PNG, JPEG, GIF, WebP,
/// AVIF, BMP, ICO or SVG; MP4 or MOV) is detected from the bytes.
#[utoipa::path(post, path = "/api/images", tag = "items", params(ImageQuery),
    request_body(content = FileBytes, content_type = "application/octet-stream", description = "Image or video file"),
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 422, description = "Not a supported image or video", body = ErrorOut),
    ))]
pub async fn upload_image(State(s): State<Shared>, Query(q): Query<ImageQuery>, body: Bytes) -> ApiResult {
    let place = Place { x: q.x, y: q.y, w: q.w, font: None, caption: q.caption, page: q.page, zone: q.zone };
    Ok(Json(ops::add_media(&s, &body, q.name.as_deref().unwrap_or("image"), place, None).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct UrlBody {
    /// Link to an image or video file, or to a web page (its preview image is used).
    url: String,
    #[serde(flatten)]
    place: Place,
}

/// Add an image or video from a link
///
/// Downloads the file into the board folder. For a link to a web page, the
/// page's preview image (og:image) is used.
#[utoipa::path(post, path = "/api/images/url", tag = "items", request_body = UrlBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Not a valid http(s) link", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 422, description = "No image or video found at the link", body = ErrorOut),
        (status = 502, description = "Download failed", body = ErrorOut),
    ))]
pub async fn image_from_url(State(s): State<Shared>, Json(b): Json<UrlBody>) -> ApiResult {
    Ok(Json(ops::add_image_url(&s, &b.url, b.place).await?))
}

/// Set a video's still
///
/// A JPEG of one of the video's frames, shown before it's played. The app's own
/// page sends this when it first shows a video; later ones are ignored.
#[utoipa::path(post, path = "/api/items/{id}/poster", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    request_body(content = FileBytes, content_type = "image/jpeg", description = "JPEG"),
    responses(
        (status = 200, description = "The item", body = ItemOut),
        (status = 400, description = "Not a JPEG, or not a video item", body = ErrorOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn set_poster(State(s): State<Shared>, UrlPath(id): UrlPath<String>, body: Bytes) -> ApiResult {
    Ok(Json(ops::set_poster(&s, &id, &body).await?))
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

/// Show an item on another page too
///
/// Adds a reference to the item on one more page (`page` is required), without
/// copying its file. The original can move to other pages freely; references
/// stay on theirs, and say where the original is in `original`. The new item has its own id, place, size and font size;
/// everything else (text, caption, tags, priority…) is shared, so changing it
/// on one page changes it on all. The other places are listed in `also_on`.
#[utoipa::path(post, path = "/api/items/{id}/show", tag = "items",
    params(("id" = String, Path, description = "Item id (any of its places)")),
    request_body = ShowBody,
    responses(
        (status = 200, description = "The new item, on that page", body = ItemOut),
        (status = 400, description = "No such page, or it's already on it", body = ErrorOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn show_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<ShowBody>) -> ApiResult {
    let place = Place { page: Some(b.page), x: b.x, y: b.y, w: b.w, font: b.font, caption: None, zone: b.zone };
    Ok(Json(ops::show_on_page(&s, &id, place).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct ShowBody {
    /// The page to show it on (id or name).
    page: String,
    /// Left edge, in canvas px. Leave out x/y to place it to the right of what's there.
    x: Option<f64>,
    /// Top edge, in canvas px.
    y: Option<f64>,
    /// Width, in canvas px. Default: the same as the original.
    w: Option<f64>,
    /// Font size in px (text only). Default: the same as the original.
    font: Option<f64>,
    /// Put it in a free spot in this zone of that page (its tag's name, or a zone's id), instead of giving x and y.
    zone: Option<String>,
}

/// Delete an item
///
/// Removes the item from its page. Its file is moved to the board's `.trash`
/// folder, not erased; `/api/items/restore` puts it back. If the same thing is
/// on other pages too (`also_on`), it stays there, and so does its file.
#[utoipa::path(delete, path = "/api/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    responses(
        (status = 200, description = "The item was removed", body = DeletedOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn delete_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<DeletedOut>> {
    Ok(Json(ops::delete(&s, &id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct RestoreBody {
    /// The removed item, as returned by `DELETE /api/items/{id}`.
    item: Item,
    /// Where its file went, as returned by `DELETE /api/items/{id}`.
    trashed: Option<String>,
}

/// Restore a removed item
///
/// Puts a removed item back, with its file from `.trash` (used for undo).
#[utoipa::path(post, path = "/api/items/restore", tag = "items", request_body = RestoreBody,
    responses(
        (status = 200, description = "The restored item", body = ItemOut),
        (status = 400, description = "The item is already on the board", body = ErrorOut),
        (status = 404, description = "The file is no longer in .trash", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn restore_item(State(s): State<Shared>, Json(b): Json<RestoreBody>) -> ApiResult {
    Ok(Json(ops::restore(&s, b.item, b.trashed.as_deref()).await?))
}

// ---------- tags ----------

#[derive(Deserialize, ToSchema)]
pub struct TagBody {
    name: Option<String>,
    color: Option<TagColor>,
    /// Assistants (MCP) don't get items with this tag unless they ask for it.
    skip: Option<bool>,
}

/// Create a tag
///
/// Adds a tag to the open board (or returns the existing tag with that name).
/// Without a colour, the next one in the palette is used.
#[utoipa::path(post, path = "/api/tags", tag = "tags", request_body = TagBody,
    responses(
        (status = 200, description = "The tag", body = Tag),
        (status = 400, description = "No name", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn create_tag(State(s): State<Shared>, Json(b): Json<TagBody>) -> ApiResult<Json<Tag>> {
    let mut tag = ops::add_tag(&s, b.name.as_deref().unwrap_or(""), b.color).await?;
    if b.skip.is_some_and(|v| v != tag.skip) {
        tag = ops::update_tag(&s, &tag.id, None, None, b.skip).await?;
    }
    Ok(Json(tag))
}

/// Change a tag
///
/// Its name, its colour, or whether assistants skip what has it.
#[utoipa::path(patch, path = "/api/tags/{id}", tag = "tags", request_body = TagBody,
    params(("id" = String, Path, description = "Tag id")),
    responses(
        (status = 200, description = "The tag", body = Tag),
        (status = 404, description = "No such tag", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn update_tag(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<TagBody>) -> ApiResult<Json<Tag>> {
    Ok(Json(ops::update_tag(&s, &id, b.name.as_deref(), b.color, b.skip).await?))
}

/// Delete a tag
///
/// Removes the tag from the board and from every item, and the zones that give it.
#[utoipa::path(delete, path = "/api/tags/{id}", tag = "tags",
    params(("id" = String, Path, description = "Tag id")),
    responses(
        (status = 200, description = "The tag was removed", body = OkOut),
        (status = 404, description = "No such tag", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn delete_tag(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult {
    ops::delete_tag(&s, &id).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------- zones ----------

#[derive(Deserialize, ToSchema)]
pub struct ZoneBody {
    /// The tag it gives (name or id; created if there's none by that name).
    tag: String,
    /// Page it's on (id or name). Default: the first page.
    page: Option<String>,
    /// Left edge, in canvas px.
    x: f64,
    /// Top edge, in canvas px.
    y: f64,
    /// Width, in canvas px.
    w: f64,
    /// Height, in canvas px.
    h: f64,
    /// Only to put back a deleted zone: the id it had.
    id: Option<String>,
}

/// Create a zone
///
/// A zone is a rectangle on a page that gives its tag to every item in it (an
/// item is in it when its middle is). Items list those tags in `zone_tags`.
/// Nothing is written on the items, so moving one out of the zone is all it
/// takes to lose the tag.
#[utoipa::path(post, path = "/api/zones", tag = "zones", request_body = ZoneBody,
    responses(
        (status = 200, description = "The zone", body = Zone),
        (status = 400, description = "Too small, no tag, or no such page", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn create_zone(State(s): State<Shared>, Json(b): Json<ZoneBody>) -> ApiResult<Json<Zone>> {
    Ok(Json(ops::add_zone(&s, &b.tag, b.page.as_deref(), [b.x, b.y, b.w, b.h], b.id).await?))
}

/// Move or resize a zone, or change its tag
///
/// Items stay where they are, unless `move_items` (or `items`) says to move them along.
#[utoipa::path(patch, path = "/api/zones/{id}", tag = "zones", request_body = ZonePatch,
    params(("id" = String, Path, description = "Zone id")),
    responses(
        (status = 200, description = "The zone", body = Zone),
        (status = 404, description = "No such zone", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn update_zone(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<ZonePatch>) -> ApiResult<Json<Zone>> {
    Ok(Json(ops::update_zone(&s, &id, b).await?))
}

/// Delete a zone
///
/// What's in it stays on the board, without the zone's tag. The tag itself stays too.
#[utoipa::path(delete, path = "/api/zones/{id}", tag = "zones",
    params(("id" = String, Path, description = "Zone id")),
    responses(
        (status = 200, description = "The zone was removed", body = OkOut),
        (status = 404, description = "No such zone", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn delete_zone(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult {
    ops::delete_zone(&s, &id).await?;
    Ok(Json(json!({ "ok": true })))
}

// ---------- pages ----------

#[derive(Deserialize, ToSchema)]
pub struct PageBody {
    name: String,
}

/// Add a page
#[utoipa::path(post, path = "/api/pages", tag = "pages", request_body = PageBody,
    responses(
        (status = 200, description = "The new page", body = Page),
        (status = 400, description = "No name, or a page with that name exists", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn create_page(State(s): State<Shared>, Json(b): Json<PageBody>) -> ApiResult<Json<Page>> {
    Ok(Json(ops::add_page(&s, &b.name).await?))
}

/// Rename a page
#[utoipa::path(patch, path = "/api/pages/{id}", tag = "pages", request_body = PageBody,
    params(("id" = String, Path, description = "Page id (or name)")),
    responses(
        (status = 200, description = "The page", body = Page),
        (status = 400, description = "No name, or a page with that name exists", body = ErrorOut),
        (status = 404, description = "No such page", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn rename_page(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<PageBody>) -> ApiResult<Json<Page>> {
    Ok(Json(ops::rename_page(&s, &id, &b.name).await?))
}

/// Delete a page
///
/// Deletes the page and everything on it (files go to the board's `.trash`
/// folder). A board always keeps at least one page.
#[utoipa::path(delete, path = "/api/pages/{id}", tag = "pages",
    params(("id" = String, Path, description = "Page id (or name)")),
    responses(
        (status = 200, description = "The page was deleted", body = OkOut),
        (status = 400, description = "It's the only page", body = ErrorOut),
        (status = 404, description = "No such page", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn delete_page(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult {
    let removed = ops::delete_page(&s, &id).await?;
    Ok(Json(json!({ "ok": true, "removed_items": removed })))
}

// ---------- generations ----------

/// List generations
///
/// Every image and video generated on the open board, newest first, with prompt,
/// model, cost, and how long it took. Failed attempts are included, and videos
/// still being made (`running`).
#[utoipa::path(get, path = "/api/generations", tag = "generate",
    responses(
        (status = 200, description = "The generation log", body = GenerationsOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn generations(State(s): State<Shared>) -> ApiResult<Json<GenerationsOut>> {
    Ok(Json(ops::generations(&s).await?))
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
pub async fn board_file(
    State(s): State<Shared>,
    UrlPath(rel): UrlPath<String>,
    Query(q): Query<SizeQuery>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    let (path, root) = {
        let app = s.app.lock().await;
        let b = app.board.as_ref().ok_or_else(|| not_found("no board is open"))?;
        (b.resolve(&rel).ok_or_else(|| not_found("not found"))?, b.root.clone())
    };
    // `?v=` names this exact version of the file (see the item's `url`), so the
    // browser may keep it without asking again.
    let forever = q.v.is_some();
    let path = match q.w {
        Some(w) => crate::thumbs::for_width(&root, &path, w).await,
        None => path,
    };
    let mut resp = serve_file(&path, &headers).await?;
    if forever && resp.status().is_success() {
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    }
    Ok(resp)
}

/// `?w=<px>`: the width the image is shown at; a smaller copy is served if that's enough.
/// `?v=`: the file's version, from the item's `url`.
#[derive(Deserialize)]
pub struct SizeQuery {
    w: Option<u32>,
    v: Option<String>,
}

#[derive(Deserialize)]
pub struct PreviewQuery {
    board: String,
    file: String,
    w: Option<u32>,
}

/// Serve an image from any board in the library (not necessarily open), for home-screen thumbnails.
pub async fn preview_file(
    Query(q): Query<PreviewQuery>,
    headers: axum::http::HeaderMap,
) -> Result<Response, ApiError> {
    let root = ops::board_dir(&q.board)?;
    let path = board::resolve_in(&root, &q.file).ok_or_else(|| not_found("not found"))?;
    let path = match q.w {
        Some(w) => crate::thumbs::for_width(&root, &path, w).await,
        None => path,
    };
    serve_file(&path, &headers).await
}

/// The most sent for one range request; the browser asks for the rest as it plays.
const MAX_PART: u64 = 4 * 1024 * 1024;

/// A `Range` header for a file of `len` bytes: first and last byte to send,
/// `Some(None)` if it's outside the file, None if it's a kind we don't do
/// (several ranges at once: the whole file is sent instead).
fn parse_range(h: &str, len: u64) -> Option<Option<(u64, u64)>> {
    let (a, b) = h.strip_prefix("bytes=")?.trim().split_once('-')?;
    let num = |s: &str| if s.is_empty() { Some(None) } else { s.parse().ok().map(Some) };
    byte_range(num(a)?, num(b)?, len)
}

/// `parse_range` once the numbers are read: `bytes=from-to`, either left out.
pub(crate) fn byte_range(from: Option<u64>, to: Option<u64>, len: u64) -> Option<Option<(u64, u64)>> {
    let last = len.saturating_sub(1);
    let (from, to) = match (from, to) {
        (None, None) => return None,
        // (the last `n` bytes)
        (None, Some(0)) => return Some(None),
        (None, Some(n)) => (len.saturating_sub(n), last),
        (Some(a), None) => (a, last),
        (Some(a), Some(b)) => (a, b.min(last)),
    };
    if from >= len {
        return Some(None);
    }
    if from > to {
        return None;
    }
    Some(Some((from, to.min(from.saturating_add(MAX_PART - 1)))))
}

async fn serve_file(path: &std::path::Path, req: &axum::http::HeaderMap) -> Result<Response, ApiError> {
    // A tag from size + modification time, so the browser can ask "still the
    // same?" and get a tiny 304 instead of the whole file again.
    let meta = tokio::fs::metadata(path).await?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let etag = format!("\"{:x}-{:x}\"", meta.len(), mtime);
    let etag_value = HeaderValue::from_str(&etag).unwrap();
    if req.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|t| t.trim() == etag)) {
        if std::env::var_os("MOODBOARD_LOG_FILES").is_some() {
            eprintln!("file {} 304", path.display());
        }
        let mut resp = StatusCode::NOT_MODIFIED.into_response();
        resp.headers_mut().insert(header::ETAG, etag_value);
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        return Ok(resp);
    }
    // Videos are asked for in parts (Safari plays them no other way).
    let range = req.get(header::RANGE).and_then(|v| v.to_str().ok())
        .filter(|_| req.get(header::IF_RANGE).is_none_or(|v| v == &etag_value))
        .and_then(|r| parse_range(r, meta.len()));
    if let Some(None) = range {
        let all = format!("bytes */{}", meta.len());
        return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, all)]).into_response());
    }
    let part = range.flatten();
    let bytes = match part {
        Some((from, to)) => {
            use tokio::io::{AsyncReadExt, AsyncSeekExt};
            let mut f = tokio::fs::File::open(path).await?;
            f.seek(std::io::SeekFrom::Start(from)).await?;
            let mut buf = vec![0; (to - from + 1) as usize];
            f.read_exact(&mut buf).await?;
            buf
        }
        None => tokio::fs::read(path).await?,
    };
    if std::env::var_os("MOODBOARD_LOG_FILES").is_some() {
        eprintln!("file {} {} bytes", path.display(), bytes.len());
    }
    let mut resp = bytes.into_response();
    if let Some((from, to)) = part {
        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
        let v = HeaderValue::from_str(&format!("bytes {from}-{to}/{}", meta.len())).unwrap();
        resp.headers_mut().insert(header::CONTENT_RANGE, v);
    }
    let h = resp.headers_mut();
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(board::mime_for(path)));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert(header::ETAG, etag_value);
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
