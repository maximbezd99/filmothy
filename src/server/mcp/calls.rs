use super::args::*;
use super::reply::text;
use super::{change, character, generate, pictures, read as reading, screens, timeline};
use crate::app::{BoardSummary, Shared};
use crate::board::nearest;
use crate::error::{Error, Result};
use crate::takes::read;
use serde_json::Value;

pub async fn call(s: &Shared, name: &str, a: Value) -> Result<Value> {
    match name {
        "list_boards" => { read::<Nothing>(a)?; Ok(boards(s).await) }
        "get_user_screen" => { read::<Nothing>(a)?; Ok(screens::screens(s).await) }
        "create_board" => create_board(s, read(a)?).await,
        "rename_board" => rename_board(s, read(a)?).await,
        "delete_board" => {
            read::<Nothing>(a)?;
            s.delete_board().await?;
            Ok(text("Deleted: it's in the trash for 7 days"))
        }
        "get_board" => reading::board(s, read(a)?).await,
        "get_items" => reading::items(s, read(a)?).await,
        "search" => reading::search(s, read(a)?).await,
        "view_images" => pictures::images(s, read(a)?).await,
        "view_page" => pictures::page(s, read(a)?).await,
        "edit_board" => change::edit(s, read(a)?).await,
        "add_media" => change::add_media(s, read(a)?).await,
        "generate_image" => generate::images(s, read(a)?).await,
        "generate_video" => generate::video(s, read(a)?).await,
        "check_generation" => generate::check(s, read(a)?).await,
        "list_generations" => generate::list(s, read(a)?).await,
        "list_models" => generate::models(s, read(a)?).await,
        "create_timeline" => timeline::create(s, read(a)?).await,
        "get_timeline" => timeline::get(s, read(a)?).await,
        "edit_timeline" => timeline::edit(s, read(a)?).await,
        "view_timeline" => timeline::view(s, read(a)?).await,
        "timeline_levels" => timeline::levels(s, read(a)?).await,
        "render_timeline" => timeline::render(s, read(a)?).await,
        "check_render" => timeline::check(s, read(a)?).await,
        "search_assets" => character::search(s, read(a)?).await,
        "create_character" => character::create(s, read(a)?).await,
        "update_character" => character::update(s, read(a)?).await,
        "get_character" => character::get(s, read(a)?).await,
        "save_style" => character::save_style(s, read(a)?).await,
        _ => {
            let near = nearest(name, super::tools::all().map(|t| t.name), 4).join(", ");
            Err(Error::invalid(format!("unknown tool `{name}` (closest: {near})")))
        }
    }
}

async fn boards(s: &Shared) -> Value {
    text(&boards_said(s).await)
}

pub async fn boards_said(s: &Shared) -> String {
    let open = |b: &BoardSummary| if b.open { ", open in the user's browser" } else { "" };
    let row = |b: &BoardSummary| format!("- {} \"{}\": {} items{}", b.id, b.name, super::lines::number(b.count), open(b));
    let rows: Vec<String> = s.boards().await.iter().map(row).collect();
    match rows.is_empty() {
        true => "There are no boards yet: create_board makes one.".into(),
        false => format!("Boards:\n{}", rows.join("\n")),
    }
}

async fn rename_board(s: &Shared, a: RenameBoard) -> Result<Value> {
    let b = s.rename_board(&a.new_name).await?;
    Ok(text(&format!("The board {} is called \"{}\" now", b.id, b.name)))
}

async fn create_board(s: &Shared, a: CreateBoard) -> Result<Value> {
    let id = s.create(&a.name, &a.pages).await?;
    s.for_user(&id, reading::board(s, GetBoard { find: None, since: None })).await?
}
