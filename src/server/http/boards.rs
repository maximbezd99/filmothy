use super::{ApiResult, Body, Params, ok, raw_json};
use crate::app::{BoardOut, BoardSummary, ErrorOut, OkOut, Screen, Shared, SyncOut};
use axum::{Json, extract::State, response::Response};
use serde::Deserialize;
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};

pub async fn state(State(s): State<Shared>) -> Json<Value> {
    let app = s.app.lock().await;
    Json(json!({
        "boards": s.boards_of(&app),
        "library": s.library.dir.display().to_string(),
        "rev": s.clock.now(),
        "trashed": s.library.trash().all().len(),
    }))
}

/// List boards
///
/// Every board in the library, the last used first.
#[utoipa::path(get, path = "/api/boards", tag = "boards",
    responses((status = 200, description = "Boards, the last used first", body = Vec<BoardSummary>)))]
pub async fn boards(State(s): State<Shared>) -> ApiResult<Json<Vec<BoardSummary>>> {
    Ok(Json(s.boards().await))
}

/// Get a board
///
/// All of a board, with all of its items. To keep up with
/// it, pass the `rev` you have as `since`: if that's recent enough, `items` has
/// only the new and changed items, and `removed` the ids of those that are gone.
#[utoipa::path(get, path = "/api/boards/{board}", tag = "boards", params(BoardQuery),
    responses((status = 200, description = "The board", body = BoardOut)))]
pub async fn board(State(s): State<Shared>, Params(q): Params<BoardQuery>) -> ApiResult<Response> {
    Ok(raw_json(s.board_json(q.since).await?))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BoardQuery {
    /// The `rev` of the board you already have: get only what changed after it.
    since: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct NameBody {
    /// The board's new name.
    name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateBody {
    /// Board name.
    name: String,
    /// The pages it starts with, by name (default: one, called Default).
    #[serde(default)]
    pages: Vec<String>,
}

/// Create a board
///
/// Makes a new, empty board in the library.
#[utoipa::path(post, path = "/api/boards", tag = "boards", request_body = CreateBody,
    responses(
        (status = 200, description = "The new board", body = BoardOut),
        (status = 400, description = "Invalid name, or a board with that name exists", body = ErrorOut),
    ))]
pub async fn create_board(State(s): State<Shared>, Body(b): Body<CreateBody>) -> ApiResult<Response> {
    let id = s.create(&b.name, &b.pages).await?;
    Ok(raw_json(s.for_user(&id, s.board_json(None)).await??))
}

/// Rename a board
///
/// Its id stays the same, and so does every address with it.
#[utoipa::path(patch, path = "/api/boards/{board}", tag = "boards", request_body = NameBody,
    responses(
        (status = 200, description = "The board, renamed", body = BoardSummary),
        (status = 400, description = "Invalid name, or a board with that name exists", body = ErrorOut),
    ))]
pub async fn rename_board(State(s): State<Shared>, Body(b): Body<NameBody>) -> ApiResult<Json<BoardSummary>> {
    Ok(Json(s.rename_board(&b.name).await?))
}

/// Delete a board
///
/// The board's folder is moved to the library's `.trash` folder, and erased after
/// 7 days: until then `/api/trash/boards/restore` puts it back.
#[utoipa::path(delete, path = "/api/boards/{board}", tag = "boards",
    responses((status = 200, description = "The board was deleted", body = OkOut)))]
pub async fn delete_board(State(s): State<Shared>) -> ApiResult<Json<Value>> {
    s.delete_board().await?;
    Ok(ok())
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SyncQuery {
    /// The revision you already have. If nothing has changed since, the request
    /// waits (up to ~25 s) and returns as soon as something changes.
    wait: Option<u64>,
    /// Only for the app's own pages: a name for the browser tab that's asking. What it shows is then in `GET /api/screens`.
    tab: Option<String>,
}

/// Check for changes
///
/// Picks up files added to or removed from the folder of the `board`, and returns its
/// current revision; without a board, that of the library. When `rev` changes, get what changed with
/// `GET /api/boards/{board}?since=`. Pass `wait` with the last revision you saw to be told about
/// the next change right away (long polling).
#[utoipa::path(post, path = "/api/sync", tag = "boards", params(SyncQuery), request_body = Screen,
    responses((status = 200, description = "Current revision", body = SyncOut)))]
pub async fn sync(State(s): State<Shared>, Params(q): Params<SyncQuery>, Body(shown): Body<Screen>) -> Json<SyncOut> {
    Json(s.sync(q.tab, shown, q.wait).await)
}
