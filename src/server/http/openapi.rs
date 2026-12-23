use super::{agent, boards, characters, files, generate, items, labels, timelines, trash};
use crate::app::Shared;
use axum::{extract::State, http::header, response::IntoResponse};
use utoipa::OpenApi;
use utoipa::openapi::{PathItem, Ref, ResponseBuilder, content::Content, path::{ParameterBuilder, ParameterIn}, schema::{ObjectBuilder, Type}, server::Server};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Filmothy API",
        description = "Filmothy: boards of images, videos, texts, sounds and timelines on pages, for making films. The user watches it live.\n\n\
START WITH `GET /api`: every request and every kind of edit on a line each, with its fields. It's enough for nearly everything; \
this file is over twenty times as long.\n\n\
- Boards are said by id: `GET /api/boards`, then `/api/boards/k3f9x2/items`. Items by number (`n`) or id.\n\
- Find: `GET …/items?text=KX-4471` looks in every text and caption, on all pages; `page`, `tag`, `kind`, `under` (a heading), `pattern` and more \
combine with it. `GET …/search?q=` also goes by what pictures show. The whole board (`GET /api/boards/{board}`) can be megabytes: ask for the part you need.\n\
- See: `GET …/pages/{page}/view` draws a page or a part of it; `GET /api/screens` says what the user has in front of them (\"this\", \"here\").\n\
- Change: `POST …/edits` with `{\"ops\": […]}` makes many changes at once, all or none, and the answer says how to undo them.\n\
- Items with a tag marked `skip` are left out unless you give `all=true`: leave them alone unless they're meant. Generating costs the user money.\n\
- x, y are canvas pixels, to the right and down; an item's are its top left corner.",
    ),
    paths(
        boards::boards,
        boards::board,
        boards::create_board,
        boards::rename_board,
        boards::delete_board,
        boards::sync,
        trash::boards,
        trash::restore_board,
        trash::empty_boards,
        agent::edits,
        agent::changes,
        agent::screens,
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
        agent::page_view,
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
        (name = "boards", description = "Boards: list, create, rename, delete, follow"),
        (name = "edits", description = "Many changes at once, what changed, and what the user is looking at"),
        (name = "items", description = "Images, videos and text on the board"),
        (
            name = "timelines",
            description = "Timelines: video edits made of other items on the board (videos, images, texts, sounds) on tracks; frames, loudness and rendering"
        ),
        (
            name = "characters",
            description = "Characters put together from an asset pack (body, face, hair, wardrobe…), made into a prompt to generate them with; and the packs"
        ),
        (name = "tags", description = "Tags on the board"),
        (name = "zones", description = "Zones: rectangles that give their tag to the items in them"),
        (name = "pages", description = "Pages of the board (every item is on one page; the same thing can be shown on several)"),
        (name = "files", description = "Files inside the board's folder"),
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
    doc.paths.paths.iter_mut().filter(|(path, _)| path.contains("{board}")).for_each(|(_, item)| name_board(item));
    doc.servers = Some(vec![Server::new(format!("http://{host}"))]);
    ([(header::CONTENT_TYPE, "application/json")], doc.to_pretty_json().unwrap())
}

/// What's the same for every request about a board.
fn name_board(item: &mut PathItem) {
    let board = ParameterBuilder::new().name("board").parameter_in(ParameterIn::Path).description(Some("The board's id"))
        .schema(Some(ObjectBuilder::new().schema_type(Type::String))).build();
    let error = Content::new(Some(Ref::from_schema_name("ErrorOut")));
    let gone = ResponseBuilder::new().description("There's no such board").content("application/json", error).build();
    for op in [&mut item.get, &mut item.post, &mut item.put, &mut item.patch, &mut item.delete].into_iter().flatten() {
        op.parameters.get_or_insert_default().insert(0, board.clone().into());
        op.responses.responses.entry("404".into()).or_insert_with(|| gone.clone().into());
    }
}
