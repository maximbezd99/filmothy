//! Tags, zones and pages of the open board.

use super::{ApiResult, ok};
use crate::app::{ErrorOut, OkOut, Shared};
use crate::board::{Page, Tag, TagColor, Zone, ZonePatch};
use axum::{
    Json,
    extract::{Path as UrlPath, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::ToSchema;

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
    Ok(Json(s.add_tag_with(b.name.as_deref().unwrap_or(""), b.color, b.skip).await?))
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
    Ok(Json(s.update_tag(&id, b.name.as_deref(), b.color, b.skip).await?))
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
pub async fn delete_tag(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    s.delete_tag(&id).await?;
    Ok(ok())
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
    Ok(Json(s.add_zone(&b.tag, b.page.as_deref(), [b.x, b.y, b.w, b.h], b.id).await?))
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
    Ok(Json(s.update_zone(&id, b).await?))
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
pub async fn delete_zone(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    s.delete_zone(&id).await?;
    Ok(ok())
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
    Ok(Json(s.add_page(&b.name).await?))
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
    Ok(Json(s.rename_page(&id, &b.name).await?))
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
pub async fn delete_page(State(s): State<Shared>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    let removed = s.delete_page(&id).await?;
    Ok(Json(json!({ "ok": true, "removed_items": removed })))
}
