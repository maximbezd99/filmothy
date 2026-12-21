//! The web server: the REST API (see /openapi.json for every endpoint), the
//! board's files and the UI's own files, plus whatever other ways in it's
//! given (MCP). Each handler is a thin way in to the app: it reads the
//! request, asks the app, and answers.

mod boards;
mod connect;
mod error;
mod files;
mod generate;
mod items;
mod labels;
pub mod openapi;
mod timelines;
pub mod ui;

pub use error::{ApiError, ApiResult};
pub use files::byte_range;

use crate::app::{MAX_UPLOAD, Shared};
use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{any, delete, get, patch, post, put},
};
use serde_json::json;
use tower_http::compression::{CompressionLayer, predicate::{DefaultPredicate, NotForContentType, Predicate}};

/// Every route: the API's, the files', the UI's, and `more` (MCP's).
pub fn router(state: Shared, ui: ui::Ui, more: Router<Shared>) -> Router {
    timelines::routes(ui::routes(Router::new(), ui))
        .route("/openapi.json", get(openapi::spec))
        // boards
        .route("/api/state", get(boards::state))
        .route("/api/boards", get(boards::boards))
        .route("/api/board", get(boards::current_board))
        .route("/api/open", post(boards::open_board))
        .route("/api/create", post(boards::create_board))
        .route("/api/close", post(boards::close_board))
        .route("/api/boards/{name}", patch(boards::rename_board).delete(boards::delete_board))
        .route("/api/sync", post(boards::sync))
        // items
        .route("/api/texts", post(items::add_text))
        .route("/api/images", post(items::upload_image))
        .route("/api/images/url", post(items::image_from_url))
        .route("/api/items/restore", post(items::restore_item))
        .route("/api/items", get(items::list_items))
        .route("/api/search", get(items::search))
        .route("/api/items/{id}/show", post(items::show_item))
        .route("/api/items/{id}/poster", post(items::set_poster))
        .route("/api/items/{id}", get(items::get_item).patch(items::update_item).delete(items::delete_item))
        // tags, zones, pages
        .route("/api/tags", post(labels::create_tag))
        .route("/api/tags/{id}", patch(labels::update_tag).delete(labels::delete_tag))
        .route("/api/zones", post(labels::create_zone))
        .route("/api/zones/{id}", patch(labels::update_zone).delete(labels::delete_zone))
        .route("/api/pages", post(labels::create_page))
        .route("/api/pages/{id}", patch(labels::rename_page).delete(labels::delete_page))
        // generating
        .route("/api/generations", get(generate::generations))
        .route("/api/images/models", get(generate::image_models))
        .route("/api/images/generate", post(generate::generate_image))
        .route("/api/videos/models", get(generate::video_models))
        .route("/api/videos/generate", post(generate::generate_video))
        .route("/api/generations/{id}/placeholder", delete(generate::dismiss_failed))
        .route("/api/settings", get(generate::get_settings))
        .route("/api/settings/openrouter", put(generate::set_key).delete(generate::remove_key))
        .route("/api/connect/{id}/start", post(connect::start))
        .route("/api/connect/{id}", get(connect::status).post(connect::paste))
        .route("/oauth/openrouter", get(connect::callback))
        .route("/api/{*rest}", any(not_found_api))
        // files
        .route("/files/{*path}", get(files::board_file))
        .route("/preview", get(files::preview_file))
        .merge(more)
        .layer(DefaultBodyLimit::max(MAX_UPLOAD))
        .layer(axum::middleware::map_response(no_stale_ui))
        // Board data, scripts and styles are text: compressed they're 4-5x
        // smaller (images, videos and live-update streams are left as they are).
        .layer(CompressionLayer::new().compress_when(DefaultPredicate::new().and(NotForContentType::const_new("video/")).and(NotForContentType::const_new("audio/"))))
        .with_state(state)
}

/// The UI's own files (page, scripts, styles) change with every new version of
/// the app. Without this, browsers (iPhone Safari especially) may keep using
/// an old copy for a while; `no-cache` makes them check for a new one each time.
async fn no_stale_ui(mut resp: Response) -> Response {
    let h = resp.headers_mut();
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    }
    resp
}

/// JSON that's written already.
fn raw_json(json: String) -> Response {
    ([(header::CONTENT_TYPE, HeaderValue::from_static("application/json"))], json).into_response()
}

/// `{"ok": true}`.
fn ok() -> Json<serde_json::Value> {
    Json(json!({ "ok": true }))
}

async fn not_found_api() -> impl IntoResponse {
    (StatusCode::NOT_FOUND, Json(json!({ "error": "no such endpoint" })))
}
