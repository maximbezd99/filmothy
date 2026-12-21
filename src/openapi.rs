//! OpenAPI spec for the REST API, generated from the handlers and types in
//! `api.rs` / `ops.rs`. Served at `/openapi.json`.

use crate::{api, generate, video};
use crate::ops::Shared;
use axum::{extract::State, http::header, response::IntoResponse};
use utoipa::{OpenApi, openapi::server::Server};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Moodboard API",
        description = "Control the Moodboard app: open and create boards, and add, move, edit and remove \
items. Item endpoints act on the board that's open in the app; changes show up in the app within a second.\n\n\
Coordinates are canvas pixels at 100% zoom: x grows to the right, y grows downward, and an item's x/y is \
its top-left corner.",
    ),
    paths(
        api::boards,
        api::current_board,
        api::open_board,
        api::create_board,
        api::close_board,
        api::rename_board,
        api::delete_board,
        api::sync,
        api::list_items,
        api::search,
        api::add_text,
        api::upload_image,
        api::image_from_url,
        api::get_item,
        api::set_poster,
        api::update_item,
        api::show_item,
        api::delete_item,
        api::restore_item,
        api::create_tag,
        api::update_tag,
        api::delete_tag,
        api::create_zone,
        api::update_zone,
        api::delete_zone,
        api::create_page,
        api::rename_page,
        api::delete_page,
        api::generations,
        api::board_file,
        generate::list_models,
        generate::generate_image,
        video::list_models,
        video::generate_video,
        video::dismiss_failed,
    ),
    // No authentication.
    security(()),
    tags(
        (name = "boards", description = "Boards: list, open, create"),
        (name = "items", description = "Images, videos and text on the open board"),
        (name = "tags", description = "Tags on the open board"),
        (name = "zones", description = "Zones: rectangles that give their tag to the items in them"),
        (name = "pages", description = "Pages of the open board (every item is on one page; the same thing can be shown on several)"),
        (name = "files", description = "Files inside the open board's folder"),
        (name = "generate", description = "Generate images and videos with OpenRouter (needs an API key, set in the app)"),
    ),
)]
pub struct ApiDoc;

pub async fn spec(State(s): State<Shared>, headers: axum::http::HeaderMap) -> impl IntoResponse {
    let mut doc = ApiDoc::openapi();
    doc.info.license = None; // no license declared in Cargo.toml
    // The address the caller used to reach us (localhost, a Tailscale IP, …).
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| format!("127.0.0.1:{}", s.port));
    doc.servers = Some(vec![Server::new(format!("http://{host}"))]);
    ([(header::CONTENT_TYPE, "application/json")], doc.to_pretty_json().unwrap())
}
