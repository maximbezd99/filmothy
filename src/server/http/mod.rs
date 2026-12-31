mod agent;
mod auth;
mod boards;
mod body;
mod characters;
mod connect;
mod error;
mod files;
mod generate;
mod index;
mod items;
mod labels;
pub mod openapi;
mod timelines;
mod trash;
pub mod ui;

use body::{Body, Id, Params};
pub use auth::behind;
pub use error::{ApiError, ApiResult};
pub use files::byte_range;

use crate::app::{By, MAX_UPLOAD, Shared, done_by};
use crate::error::Error;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, RawPathParams, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{any, delete, get, patch, post, put},
};
use serde_json::json;
use tower_http::compression::{CompressionLayer, predicate::{DefaultPredicate, NotForContentType, Predicate}};

pub fn router(state: Shared, ui: ui::Ui, more: Router<Shared>) -> Router {
    let on_board = axum::middleware::from_fn_with_state(state.clone(), on_that_board);
    ui::routes(Router::new(), ui)
        .route("/openapi.json", get(openapi::spec))
        .route("/api", get(index::index))
        .route("/api/account", get(auth::account))
        .route("/api/state", get(boards::state))
        .route("/api/sync", post(boards::sync))
        .route("/api/screens", get(agent::screens))
        .route("/api/boards", get(boards::boards).post(boards::create_board))
        .nest("/api/boards/{board}", of_board().route_layer(on_board))
        .route("/api/trash/boards", get(trash::boards).delete(trash::empty_boards))
        .route("/api/trash/boards/restore", post(trash::restore_board))
        .route("/api/packs", get(characters::packs))
        .route("/api/packs/{id}", get(characters::pack))
        .route("/api/packs/{id}/thumbs/{item}", get(characters::thumb))
        .route("/api/images/models", get(generate::image_models))
        .route("/api/videos/models", get(generate::video_models))
        .route("/api/settings", get(generate::get_settings))
        .route("/api/settings/openrouter", put(generate::set_key).delete(generate::remove_key))
        .route("/api/connect/{id}/start", post(connect::start))
        .route("/api/connect/{id}", get(connect::status).post(connect::paste))
        .route("/oauth/openrouter", get(connect::callback))
        .route("/api/{*rest}", any(not_found_api))
        .route("/files/{board}/{*path}", get(files::board_file))
        .route("/trash/{board}/{*path}", get(files::trashed_board_file))
        .layer(axum::middleware::from_fn(by_user))
        .merge(more)
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
        .layer(axum::middleware::map_response(no_stale_ui))
        .layer(CompressionLayer::new().compress_when(
            DefaultPredicate::new().and(NotForContentType::const_new("video/")).and(NotForContentType::const_new("audio/")),
        ))
        .with_state(state)
}

fn of_board() -> Router<Shared> {
    characters::routes(timelines::routes(Router::new()))
        .route("/", get(boards::board).patch(boards::rename_board).delete(boards::delete_board))
        .route("/trash", get(trash::items).delete(trash::empty_items))
        .route("/edits", post(agent::edits))
        .route("/changes", get(agent::changes))
        .route("/texts", post(items::add_text))
        .route("/images", post(items::upload_image))
        .route("/images/url", post(items::image_from_url))
        .route("/images/generate", post(generate::generate_image))
        .route("/videos/generate", post(generate::generate_video))
        .route("/items/restore", post(items::restore_item))
        .route("/items", get(items::list_items))
        .route("/search", get(items::search))
        .route("/items/{id}/show", post(items::show_item))
        .route("/items/{id}/poster", post(items::set_poster))
        .route("/items/{id}", get(items::get_item).patch(items::update_item).delete(items::delete_item))
        .route("/tags", post(labels::create_tag))
        .route("/tags/{id}", patch(labels::update_tag).delete(labels::delete_tag))
        .route("/zones", post(labels::create_zone))
        .route("/zones/{id}", patch(labels::update_zone).delete(labels::delete_zone))
        .route("/pages", post(labels::create_page))
        .route("/pages/{id}", patch(labels::rename_page).delete(labels::delete_page))
        .route("/pages/{id}/view", get(agent::page_view))
        .route("/generations", get(generate::generations))
        .route("/generations/{id}/placeholder", delete(generate::dismiss_failed).patch(generate::move_placeholder))
}

async fn on_that_board(State(s): State<Shared>, params: RawPathParams, req: Request, next: Next) -> ApiResult<Response> {
    let id = params.iter().find(|p| p.0 == "board").map(|p| p.1).ok_or_else(|| Error::internal("this address has no board"))?;
    Ok(s.for_user(id, next.run(req)).await?)
}

async fn by_user(req: Request, next: Next) -> Response {
    done_by(By::User, next.run(req)).await
}

/// Without `no-cache`, browsers (iPhone Safari especially) may keep using an
/// old UI for a while after an update.
async fn no_stale_ui(mut resp: Response) -> Response {
    let h = resp.headers_mut();
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    resp
}

fn raw_json(json: String) -> Response {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], json).into_response()
}

fn ok() -> Json<serde_json::Value> {
    Json(json!({ "ok": true }))
}

async fn not_found_api() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "no such endpoint" })))
}
