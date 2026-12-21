//! Items on the open board: reading, adding, changing, removing, searching.

use super::{ApiResult, raw_json};
use crate::app::{DeletedOut, ErrorOut, ItemOut, ItemsOut, Pick, SearchOut, Shared};
use crate::board::{Item, ItemPatch, Place};
use axum::{
    Json,
    body::Bytes,
    extract::{Path as UrlPath, Query, State},
    response::Response,
};
use serde::Deserialize;
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};


/// Get an item
#[utoipa::path(get, path = "/api/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    responses(
        (status = 200, description = "The item", body = ItemOut),
        (status = 404, description = "No such item", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn get_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    Ok(Json(s.item(&id).await?))
}

/// List items, by page or tag
///
/// Items with a tag marked `skip` are left out, unless that's the tag asked
/// for, or `all=true`. (`GET /api/board` always has every item.)
#[utoipa::path(get, path = "/api/items", tag = "items", params(Pick),
    responses(
        (status = 200, description = "The items", body = ItemsOut),
        (status = 404, description = "No such page or tag", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
    ))]
pub async fn list_items(State(s): State<Shared>, Query(q): Query<Pick>) -> ApiResult<Response> {
    Ok(raw_json(s.picked_json(&q).await?))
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
        (status = 200, description = "The items found", body = SearchOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 428, description = "No OpenRouter key yet", body = ErrorOut),
    ))]
pub async fn search(State(s): State<Shared>, Query(q): Query<SearchQuery>) -> ApiResult<Json<SearchOut>> {
    Ok(Json(s.search(q.q.as_deref().unwrap_or(""), q.limit.unwrap_or(20), q.page.as_deref()).await?))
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
pub async fn add_text(State(s): State<Shared>, Json(b): Json<TextBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.add_text(&b.text, b.place).await?))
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

/// Upload an image, video or sound
///
/// Send the file as the request body. The format (PNG, JPEG, GIF, WebP,
/// AVIF, BMP, ICO or SVG; MP4 or MOV; MP3, WAV, M4A, AAC, Ogg, Opus or FLAC)
/// is detected from the bytes.
#[utoipa::path(post, path = "/api/images", tag = "items", params(ImageQuery),
    request_body(content = FileBytes, content_type = "application/octet-stream", description = "Image or video file"),
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 422, description = "Not a supported image or video", body = ErrorOut),
    ))]
pub async fn upload_image(State(s): State<Shared>, Query(q): Query<ImageQuery>, body: Bytes) -> ApiResult<Json<Value>> {
    let place = Place { x: q.x, y: q.y, w: q.w, font: None, caption: q.caption, page: q.page, zone: q.zone };
    Ok(Json(s.add_media(&body, q.name.as_deref().unwrap_or("image"), place, None).await?))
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
pub async fn image_from_url(State(s): State<Shared>, Json(b): Json<UrlBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.add_image_url(&b.url, b.place).await?))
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
pub async fn set_poster(State(s): State<Shared>, UrlPath(id): UrlPath<String>, body: Bytes) -> ApiResult<Json<Value>> {
    Ok(Json(s.set_poster(&id, &body).await?))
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
pub async fn update_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<PatchBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.update(&id, b.patch, b.front).await?))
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
pub async fn show_item(State(s): State<Shared>, UrlPath(id): UrlPath<String>, Json(b): Json<ShowBody>) -> ApiResult<Json<Value>> {
    let place = Place { page: Some(b.page), x: b.x, y: b.y, w: b.w, font: b.font, caption: None, zone: b.zone };
    Ok(Json(s.show_on_page(&id, place).await?))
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
    Ok(Json(s.delete(&id).await?))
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
pub async fn restore_item(State(s): State<Shared>, Json(b): Json<RestoreBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.restore(b.item, b.trashed.as_deref()).await?))
}
