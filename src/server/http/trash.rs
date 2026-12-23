use super::{ApiResult, Body, ok};
use crate::app::{BoardSummary, ErrorOut, OkOut, Shared, TrashedBoard, TrashedItem};
use axum::{Json, extract::State};
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

/// List deleted items
///
/// What was deleted from the board in the last 7 days, the latest first.
/// After that it's erased. `/api/boards/{board}/items/restore` puts an item back.
#[utoipa::path(get, path = "/api/boards/{board}/trash", tag = "items",
    responses(
        (status = 200, description = "The deleted items", body = Vec<TrashedItem>),
    ))]
pub async fn items(State(s): State<Shared>) -> ApiResult<Json<Vec<TrashedItem>>> {
    Ok(Json(s.trashed_items().await?))
}

/// List deleted boards
///
/// Boards deleted in the last 7 days, the latest first. After that they're erased.
#[utoipa::path(get, path = "/api/trash/boards", tag = "boards",
    responses((status = 200, description = "The deleted boards", body = Vec<TrashedBoard>)))]
pub async fn boards(State(s): State<Shared>) -> ApiResult<Json<Vec<TrashedBoard>>> {
    Ok(Json(s.trashed_boards().await))
}

/// Empty the board's trash
///
/// Erases everything deleted from the board now, for good.
#[utoipa::path(delete, path = "/api/boards/{board}/trash", tag = "items",
    responses(
        (status = 200, description = "The trash is empty", body = OkOut),
        (status = 500, description = "Something couldn't be erased; the rest was", body = ErrorOut),
    ))]
pub async fn empty_items(State(s): State<Shared>) -> ApiResult<Json<Value>> {
    s.empty_trash().await?;
    Ok(ok())
}

/// Empty the library's trash
///
/// Erases all deleted boards now, for good.
#[utoipa::path(delete, path = "/api/trash/boards", tag = "boards",
    responses(
        (status = 200, description = "The trash is empty", body = OkOut),
        (status = 500, description = "Something couldn't be erased; the rest was", body = ErrorOut),
    ))]
pub async fn empty_boards(State(s): State<Shared>) -> ApiResult<Json<Value>> {
    s.empty_library_trash().await?;
    Ok(ok())
}

#[derive(Deserialize, ToSchema)]
pub struct RestoreBoardBody {
    /// The deleted board's `id`, from `GET /api/trash/boards`.
    board: String,
}

/// Restore a deleted board
///
/// Puts it back in the library with everything on it, by the id it had. It gets a number after
/// its name if there's another board by that name now.
#[utoipa::path(post, path = "/api/trash/boards/restore", tag = "boards", request_body = RestoreBoardBody,
    responses(
        (status = 200, description = "The board, back in the library", body = BoardSummary),
        (status = 404, description = "It's no longer in the trash", body = ErrorOut),
    ))]
pub async fn restore_board(State(s): State<Shared>, Body(b): Body<RestoreBoardBody>) -> ApiResult<Json<BoardSummary>> {
    Ok(Json(s.restore_board(&b.board).await?))
}
