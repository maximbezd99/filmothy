use super::{boards, characters, files, generate, items, labels, timelines, trash};
use crate::app::Shared;
use axum::{extract::State, http::header, response::IntoResponse};
use utoipa::{OpenApi, openapi::server::Server};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Filmothy API",
        description = "Control the Filmothy app: open and create boards, and add, move, edit and remove \
items. Item endpoints act on the board that's open in the app; changes show up in the app within a second.\n\n\
Coordinates are canvas pixels at 100% zoom: x grows to the right, y grows downward, and an item's x/y is \
its top-left corner.",
    ),
    paths(
        boards::boards,
        boards::current_board,
        boards::open_board,
        boards::create_board,
        boards::close_board,
        boards::rename_board,
        boards::delete_board,
        boards::sync,
        trash::boards,
        trash::restore_board,
        trash::empty_boards,
        items::list_items,
        items::search,
        items::add_text,
        items::upload_image,
        items::image_from_url,
        items::get_item,
        items::set_poster,
        items::update_item,
        items::show_item,
        items::delete_item,
        items::restore_item,
        trash::items,
        trash::empty_items,
        timelines::create,
        timelines::list,
        timelines::get,
        timelines::edit,
        timelines::replace,
        timelines::frame,
        timelines::frames,
        timelines::live,
        timelines::levels,
        timelines::render,
        timelines::render_status,
        timelines::stop_render,
        characters::packs,
        characters::pack,
        characters::thumb,
        characters::create,
        characters::get,
        characters::update,
        characters::add_style,
        characters::update_style,
        labels::create_tag,
        labels::update_tag,
        labels::delete_tag,
        labels::create_zone,
        labels::update_zone,
        labels::delete_zone,
        labels::create_page,
        labels::rename_page,
        labels::delete_page,
        generate::generations,
        files::board_file,
        generate::image_models,
        generate::generate_image,
        generate::video_models,
        generate::generate_video,
        generate::dismiss_failed,
        generate::move_placeholder,
    ),
    security(()),
    tags(
        (name = "boards", description = "Boards: list, open, create"),
        (name = "items", description = "Images, videos and text on the open board"),
        (
            name = "timelines",
            description = "Timelines: video edits made of other items on the board (videos, images, texts, sounds) on tracks; frames, loudness and rendering"
        ),
        (
            name = "characters",
            description = "Characters put together from an asset pack (body, face, hair, wardrobe…), made into a prompt to generate them with; and the packs"
        ),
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
    doc.info.license = None;
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(str::to_string)
        .unwrap_or_else(|| format!("127.0.0.1:{}", s.port));
    doc.servers = Some(vec![Server::new(format!("http://{host}"))]);
    ([(header::CONTENT_TYPE, "application/json")], doc.to_pretty_json().unwrap())
}
