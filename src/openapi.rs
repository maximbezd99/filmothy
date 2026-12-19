//! OpenAPI spec for the REST API, generated from the handlers and types in
//! `api.rs` / `ops.rs`. Served at `/openapi.json`.

use crate::api;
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
        api::sync,
        api::add_text,
        api::upload_image,
        api::image_from_url,
        api::get_item,
        api::update_item,
        api::delete_item,
        api::board_file,
    ),
    tags(
        (name = "boards", description = "Boards: list, open, create"),
        (name = "items", description = "Images and text on the open board"),
        (name = "files", description = "Files inside the open board's folder"),
    ),
)]
pub struct ApiDoc;

pub async fn spec(State(s): State<Shared>) -> impl IntoResponse {
    let mut doc = ApiDoc::openapi();
    doc.info.license = None; // no license declared in Cargo.toml
    doc.servers = Some(vec![Server::new(format!("http://127.0.0.1:{}", s.port))]);
    ([(header::CONTENT_TYPE, "application/json")], doc.to_pretty_json().unwrap())
}
