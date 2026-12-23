//! For assistants and scripts: many edits at once, what changed, what the user sees.

use super::{ApiResult, Body, Id, Params};
use crate::app::{ChangesOut, EditsOut, ErrorOut, ScreenOut, Shared};
use crate::board::edit::{Edit, read_edits};
use axum::{
    Json,
    extract::State,
    http::header,
    response::IntoResponse,
};
use serde::Deserialize;
use serde_json::Value;
use utoipa::{IntoParams, ToSchema};

#[derive(Deserialize, ToSchema)]
pub struct EditsBody {
    #[schema(value_type = Vec<Edit>)]
    ops: Vec<Value>,
}

/// Make several edits
///
/// Any change to items, pages, tags and zones: a list of edits, made in order as one revision, all or none.
/// `items` are numbers (or ids), `"@1"` for what the first edit made, or an object saying which (as `GET /api/boards/{board}/items`
/// takes it). The answer says what each did; an edit `{"op": "undo", "rev": …}` takes them back.
#[utoipa::path(post, path = "/api/boards/{board}/edits", tag = "edits", request_body = EditsBody,
    responses(
        (status = 200, description = "What was done", body = EditsOut),
        (status = 400, description = "One of them can't be made: which, why, and what would work. Nothing was changed", body = ErrorOut),
        (status = 404, description = "Something named isn't there. Nothing was changed", body = ErrorOut),
    ))]
pub async fn edits(State(s): State<Shared>, Body(b): Body<EditsBody>) -> ApiResult<Json<EditsOut>> {
    Ok(Json(s.edit(&read_edits(b.ops)?).await?))
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct SinceQuery {
    /// Only what changed after this revision.
    since: Option<u64>,
    /// How many: the first after `since`, or else the last ones (default 50, at most 500).
    limit: Option<usize>,
}

/// What changed, and who did it
///
/// The board's revisions, in words: the last ones, or those after `since`. To follow a board, give the `rev` of one answer
/// as `since` to the next.
#[utoipa::path(get, path = "/api/boards/{board}/changes", tag = "edits", params(SinceQuery),
    responses(
        (status = 200, description = "The changes", body = ChangesOut),
        (status = 400, description = "Something in the address isn't known, or can't be read", body = ErrorOut),
    ))]
pub async fn changes(State(s): State<Shared>, Params(q): Params<SinceQuery>) -> ApiResult<Json<ChangesOut>> {
    Ok(Json(s.revisions(q.since, q.limit.unwrap_or(50).clamp(1, 500)).await?))
}

/// What the user sees
///
/// Every page of the app that's open in a browser of the user's, the one in front and used last first: which board and page
/// it shows, what part of it, what's selected. That's what they mean by "this" and "here".
#[utoipa::path(get, path = "/api/screens", tag = "edits",
    responses((status = 200, description = "The pages; if none is open, the last one that was", body = Vec<ScreenOut>)))]
pub async fn screens(State(s): State<Shared>) -> Json<Vec<ScreenOut>> {
    Json(s.screens())
}

#[derive(Deserialize, IntoParams)]
#[serde(deny_unknown_fields)]
#[into_params(parameter_in = Query)]
pub struct MapQuery {
    /// Only this part: `x,y,width,height`.
    within: Option<String>,
}

/// See a page's layout
///
/// A drawing of the page, or of a part of it: pictures where they lie, texts as boxes, zones as outlines, each item with its number.
#[utoipa::path(get, path = "/api/boards/{board}/pages/{id}/view", tag = "pages",
    params(("id" = String, Path, description = "Page id (or name)"), MapQuery),
    responses(
        (status = 200, description = "A JPEG", content_type = "image/jpeg"),
        (status = 400, description = "The page is empty, or has too many items to draw at once", body = ErrorOut),
        (status = 404, description = "No such page", body = ErrorOut),
    ))]
pub async fn page_view(State(s): State<Shared>, Id(id): Id, Params(q): Params<MapQuery>) -> ApiResult<impl IntoResponse> {
    let map = s.page_map(Some(&id), q.within.as_deref().map(crate::board::area).transpose()?).await?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], map.jpeg))
}
