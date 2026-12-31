use super::{ApiResult, Body, Id, Params, raw_json};
use crate::app::{DeletedOut, ErrorOut, ItemOut, ItemsOut, SearchOut, Part, Shared};
use crate::error::Error;
use crate::board::{Item, ItemKey, ItemPatch, Kind, Pick, Place};
use axum::{
    Json,
    body::Bytes,
    extract::State,
    response::Response,
};
use serde::Deserialize;
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};

/// Get an item
#[utoipa::path(get, path = "/api/boards/{board}/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    responses(
        (status = 200, description = "The item", body = ItemOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn get_item(State(s): State<Shared>, Id(id): Id) -> ApiResult<Json<Value>> {
    Ok(Json(s.item(&id).await?))
}

/// Spelled out, as a flattened `Pick` doesn't work with query strings.
#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct ItemsQuery {
    /// Only on this page (its name or id). Left out: on every page.
    page: Option<String>,
    /// Only with this tag (name or id), whether it's their own or from a zone they're in.
    tag: Option<String>,
    /// Only those without any tag, so outside every zone.
    #[serde(default)]
    untagged: bool,
    /// Only this kind.
    kind: Option<Kind>,
    /// Only those with this phrase in their text or caption. Case is ignored, and a number is only found whole:
    /// `S10` finds "S10a take 1", not "S100a".
    text: Option<String>,
    /// The same, for a regular expression.
    pattern: Option<String>,
    /// Only what's under this heading (its words, or its number), down to the next one.
    under: Option<String>,
    /// Only what's in this part of the page (by its middle): `x,y,width,height`.
    within: Option<String>,
    /// Also those with a tag marked `skip`. Otherwise they're left out, unless that tag is the one asked for.
    #[serde(default)]
    all: bool,
    /// The last added first, instead of in reading order.
    #[serde(default)]
    newest: bool,
    /// The place in the list to go on from: 1 is the first.
    from: Option<usize>,
    /// How many (default 200, at most 1000).
    limit: Option<usize>,
}

/// List items
///
/// Those that match all of what's given, in reading order, page by page (or the newest first). Items with a tag marked `skip`
/// are left out, unless that's the tag asked
/// for, or `all=true`. (`GET /api/board` always has every item.)
#[utoipa::path(get, path = "/api/boards/{board}/items", tag = "items", params(ItemsQuery),
    responses(
        (status = 200, description = "The items", body = ItemsOut),
        (status = 400, description = "A filter that isn't one, or can't be read", body = ErrorOut),
        (status = 404, description = "No such page or tag", body = ErrorOut),
    ))]
pub async fn list_items(State(s): State<Shared>, Params(q): Params<ItemsQuery>) -> ApiResult<Response> {
    let ItemsQuery { page, tag, untagged, kind, text, pattern, under, within, all, newest, from, limit } = q;
    let within = within.as_deref().map(crate::board::area).transpose()?;
    let which = Pick { page, tag, untagged, kind, text, pattern, under, within, all };
    Ok(raw_json(s.picked_json(&which, newest, from.unwrap_or(1), limit.unwrap_or(200).clamp(1, 1000)).await?))
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct SearchQuery {
    /// What to look for, in words: what a picture shows, what happens in a
    /// video, what a text is about. Leave it out to see how much of the board
    /// can be searched yet.
    q: Option<String>,
    /// How many of each, pictures and texts (default 20, at most 200).
    limit: Option<usize>,
    /// Only items on this page (name or id).
    page: Option<String>,
    /// Only with this tag (name or id), whether it's their own or from a zone they're in.
    tag: Option<String>,
    /// Only this kind.
    kind: Option<Kind>,
}

/// Search the board
///
/// Items closest to what's asked, best first: images by what they show,
/// videos by their keyframes (with the moment that matches), texts by what
/// they say. Pictures (images and videos) and texts come as two lists, each
/// ranked on its own: their scores can't be compared. Needs an OpenRouter key: the board's pictures and texts are made
/// searchable in the background with Gemini Embedding 2 (about $0.12 per
/// thousand pictures, once).
#[utoipa::path(get, path = "/api/boards/{board}/search", tag = "items", params(SearchQuery),
    responses(
        (status = 200, description = "The items found", body = SearchOut),
        (status = 428, description = "No OpenRouter key yet", body = ErrorOut),
    ))]
pub async fn search(State(s): State<Shared>, Params(q): Params<SearchQuery>) -> ApiResult<Json<SearchOut>> {
    let among = Pick { page: q.page, tag: q.tag, kind: q.kind, all: true, ..Default::default() };
    Ok(Json(s.search(q.q.as_deref().unwrap_or(""), q.limit.unwrap_or(20), &among).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct TextBody {
    /// The text: a word, phrase or note. Saved as a .md file.
    text: String,
    #[serde(flatten)]
    place: Place,
}

/// Add text
#[utoipa::path(post, path = "/api/boards/{board}/texts", tag = "items", request_body = TextBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Empty text", body = ErrorOut),
    ))]
pub async fn add_text(State(s): State<Shared>, Body(b): Body<TextBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.add_text(&b.text, b.place).await?))
}

/// Spelled out, as a flattened `Place` doesn't work with query strings.
#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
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
    /// Put it in the first free spot below this item (id or number), instead of giving x and y.
    below: Option<String>,
    /// The same, to the right of this item.
    right_of: Option<String>,
    /// How far from that item, in px (default 24).
    gap: Option<f64>,
    /// For a file sent in parts, one request after the other: 8 to 64 letters and digits you make up for it. Goes with `from` and `size`.
    upload: Option<String>,
    /// Where in the file this part starts, in bytes. A part can be sent again.
    from: Option<u64>,
    /// How large the whole file is, in bytes.
    size: Option<u64>,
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
/// is detected from the bytes. A large one can be sent in parts, with `upload`, `from` and `size`:
/// the answer is `{"received": bytes}` till the last one, then the item.
#[utoipa::path(post, path = "/api/boards/{board}/images", tag = "items", params(ImageQuery),
    request_body(content = FileBytes, content_type = "application/octet-stream", description = "Image or video file"),
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 422, description = "Not a supported image or video", body = ErrorOut),
    ))]
pub async fn upload_image(State(s): State<Shared>, Params(q): Params<ImageQuery>, body: Bytes) -> ApiResult<Json<Value>> {
    let place = Place {
        x: q.x, y: q.y, w: q.w, font: None, caption: q.caption, page: q.page, zone: q.zone,
        below: q.below.map(ItemKey), right_of: q.right_of.map(ItemKey), gap: q.gap,
    };
    let name = q.name.as_deref().unwrap_or("image");
    Ok(Json(match (q.upload, q.from, q.size) {
        (None, None, None) => s.add_media(&body, name, place, None).await?,
        (Some(upload), Some(from), Some(size)) => s.add_part(&body, Part { upload, from, size }, name, place).await?,
        _ => return Err(Error::invalid("a file sent in parts needs `upload`, `from` and `size`, all three").into()),
    }))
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
#[utoipa::path(post, path = "/api/boards/{board}/images/url", tag = "items", request_body = UrlBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Not a valid http(s) link", body = ErrorOut),
        (status = 422, description = "No image or video found at the link", body = ErrorOut),
        (status = 502, description = "Download failed", body = ErrorOut),
    ))]
pub async fn image_from_url(State(s): State<Shared>, Body(b): Body<UrlBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.add_image_url(&b.url, b.place).await?))
}

/// Set a video's still
///
/// A JPEG of one of the video's frames, shown before it's played. The app's own
/// page sends this when it first shows a video; later ones are ignored.
#[utoipa::path(post, path = "/api/boards/{board}/items/{id}/poster", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    request_body(content = FileBytes, content_type = "image/jpeg", description = "JPEG"),
    responses(
        (status = 200, description = "The item", body = ItemOut),
        (status = 400, description = "Not a JPEG, or not a video item", body = ErrorOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn set_poster(State(s): State<Shared>, Id(id): Id, body: Bytes) -> ApiResult<Json<Value>> {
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
/// Move, resize or edit an item. Only the fields given are changed. `tags` are all it has from now on, by name or id: the id
/// of a tag that's gone is left out.
#[utoipa::path(patch, path = "/api/boards/{board}/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    request_body = PatchBody,
    responses(
        (status = 200, description = "The updated item", body = ItemOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn update_item(State(s): State<Shared>, Id(id): Id, Body(b): Body<PatchBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.update(&id, b.patch, b.front).await?))
}

/// Show an item on another page too
///
/// Adds a reference to the item on one more page (`page` is required), without
/// copying its file. The original can move to other pages freely; references
/// stay on theirs, and say where the original is in `original`. The new item has its own id, place, size and font size;
/// everything else (text, caption, tags, priority…) is shared, so changing it
/// on one page changes it on all. The other places are listed in `also_on`.
#[utoipa::path(post, path = "/api/boards/{board}/items/{id}/show", tag = "items",
    params(("id" = String, Path, description = "Item id (any of its places)")),
    request_body = ShowBody,
    responses(
        (status = 200, description = "The new item, on that page", body = ItemOut),
        (status = 400, description = "No such page, or it's already on it", body = ErrorOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn show_item(State(s): State<Shared>, Id(id): Id, Body(b): Body<ShowBody>) -> ApiResult<Json<Value>> {
    let place = Place { page: Some(b.page), x: b.x, y: b.y, w: b.w, font: b.font, zone: b.zone, ..Default::default() };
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
/// folder, and erased after 7 days: until then `/api/boards/{board}/items/restore` puts it back. If the same thing is
/// on other pages too (`also_on`), it stays there, and so does its file.
#[utoipa::path(delete, path = "/api/boards/{board}/items/{id}", tag = "items",
    params(("id" = String, Path, description = "Item id")),
    responses(
        (status = 200, description = "The item was removed", body = DeletedOut),
        (status = 404, description = "No such item", body = ErrorOut),
    ))]
pub async fn delete_item(State(s): State<Shared>, Id(id): Id) -> ApiResult<Json<DeletedOut>> {
    Ok(Json(s.delete(&id).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct RestoreBody {
    /// The removed item, as returned by `DELETE /api/boards/{board}/items/{id}` or `GET /api/boards/{board}/trash`.
    item: Item,
    /// Where its file went, as returned with it.
    trashed: Option<String>,
}

/// Restore a removed item
///
/// Puts a removed item back where it was, with its file from `.trash`.
#[utoipa::path(post, path = "/api/boards/{board}/items/restore", tag = "items", request_body = RestoreBody,
    responses(
        (status = 200, description = "The restored item", body = ItemOut),
        (status = 400, description = "The item is already on the board", body = ErrorOut),
        (status = 404, description = "The file is no longer in .trash", body = ErrorOut),
    ))]
// Not a `Body`: an item as it was given has more to it than this reads.
pub async fn restore_item(State(s): State<Shared>, Json(b): Json<RestoreBody>) -> ApiResult<Json<Value>> {
    Ok(Json(s.restore(b.item, b.trashed.as_deref()).await?))
}
