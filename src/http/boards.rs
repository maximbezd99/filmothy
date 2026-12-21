//! Boards: listing, opening, creating, renaming, deleting, closing, keeping up.

use super::{ApiResult, ok, raw_json};
use crate::app::{BoardOut, BoardSummary, ErrorOut, OkOut, Shared, SyncOut};
use crate::board::display_path;
use axum::{
    Json,
    extract::{Path as UrlPath, Query, State},
    response::Response,
};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};

/// Everything the web UI needs on load.
pub async fn state(State(s): State<Shared>) -> Response {
    let app = s.app.lock().await;
    let rest = json!({
        "boards": s.boards_of(&app),
        "home": dirs::home_dir().map(|h| display_path(&h)),
        "library": display_path(&s.library.dir),
        "rev": s.clock.now(),
    });
    let board = s.page_of(&app, None).unwrap_or_else(|| "null".into());
    raw_json(format!(r#"{{"board":{board},{}"#, &rest.to_string()[1..]))
}

/// List boards
///
/// Every board in the library, most recently opened first.
#[utoipa::path(get, path = "/api/boards", tag = "boards",
    responses((status = 200, description = "Boards, most recently opened first", body = Vec<BoardSummary>)))]
pub async fn boards(State(s): State<Shared>) -> ApiResult<Json<Vec<BoardSummary>>> {
    Ok(Json(s.boards().await))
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
pub async fn current_board(State(s): State<Shared>, Query(q): Query<BoardQuery>) -> ApiResult<Response> {
    Ok(raw_json(s.page(q.since).await?))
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
pub async fn open_board(State(s): State<Shared>, Json(b): Json<NameBody>) -> ApiResult<Response> {
    s.open(&b.name).await?;
    Ok(raw_json(s.page(None).await?))
}

/// Create a board
///
/// Creates a new, empty board in the library and opens it.
#[utoipa::path(post, path = "/api/create", tag = "boards", request_body = NameBody,
    responses(
        (status = 200, description = "The new board, now open", body = BoardOut),
        (status = 400, description = "Invalid name, or a board with that name exists", body = ErrorOut),
    ))]
pub async fn create_board(State(s): State<Shared>, Json(b): Json<NameBody>) -> ApiResult<Response> {
    s.create(&b.name).await?;
    Ok(raw_json(s.page(None).await?))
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
    Ok(Json(s.rename_board(&name, &b.name).await?))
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
pub async fn delete_board(State(s): State<Shared>, UrlPath(name): UrlPath<String>) -> ApiResult<Json<Value>> {
    s.delete_board(&name).await?;
    Ok(ok())
}

/// Close the open board
#[utoipa::path(post, path = "/api/close", tag = "boards", responses((status = 200, description = "The board was closed", body = OkOut)))]
pub async fn close_board(State(s): State<Shared>) -> Json<Value> {
    s.close().await;
    ok()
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
pub async fn sync(State(s): State<Shared>, Query(q): Query<SyncQuery>) -> Json<SyncOut> {
    Json(match q.wait {
        Some(since) => s.sync_wait(since).await,
        None => s.sync().await,
    })
}
