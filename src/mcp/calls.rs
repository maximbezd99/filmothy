use super::args::{self, *};
use super::present::{
    BRIEF_TEXT, Detail, page_name, present_board, present_generation, present_generations, present_item, present_page, px, tag_out, text_result,
};
use super::{character, timeline, view};
use crate::app::{AppState, GenerateBody, Pick, RefInput, Shared, VideoBody, pick};
use crate::board::{ItemPatch, TagColor, Zone, ZonePatch};
use crate::error::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

fn read<T: DeserializeOwned>(args: Value) -> Result<T> {
    serde_json::from_value(args).map_err(|e| Error::invalid(e.to_string().replace("missing field `", "missing `")))
}

pub async fn call(s: &Shared, name: &str, a: Value) -> Result<Value> {
    match name {
        "list_boards" => Ok(list_boards(s).await),
        "open_board" => { s.open(&read::<OpenBoard>(a)?.name).await?; get_board(s).await }
        "create_board" => { s.create(&read::<Name>(a)?.name).await?; get_board(s).await }
        "rename_board" => { let a: RenameBoard = read(a)?; Ok(text_result(&json!({ "board": s.rename_board(&a.board, &a.name).await?.name }))) }
        "delete_board" => { let a: args::DeleteBoard = read(a)?; s.delete_board(&a.board).await?; Ok(text_result(&json!({ "deleted": a.board }))) }
        "get_board" => get_board(s).await,
        "get_page" => get_page(s, read(a)?).await,
        "get_item" => get_item(s, &read::<Id>(a)?.id).await,
        "create_page" => Ok(text_result(&json!({ "page": s.add_page(&read::<CreatePage>(a)?.name).await?.name }))),
        "rename_page" => { let a: RenamePage = read(a)?; Ok(text_result(&json!({ "page": s.rename_page(&a.page, &a.name).await?.name }))) }
        "delete_page" => Ok(text_result(&json!({ "deleted": true, "removed_items": s.delete_page(&read::<args::DeletePage>(a)?.page).await? }))),
        "view_images" => view::images(s, read(a)?).await,
        "search" => view::search(s, read(a)?).await,
        "add_text" => { let a: AddText = read(a)?; item_result(s, s.add_text(&a.text, a.at.place(a.font_size, None)).await?).await }
        "add_image_from_url" => { let a: AddFromUrl = read(a)?; item_result(s, s.add_image_url(&a.url, a.at.place(None, a.caption)).await?).await }
        "add_image_from_base64" => add_from_base64(s, read(a)?).await,
        "update_item" => update_item(s, read(a)?).await,
        "show_on_page" => show_on_page(s, read(a)?).await,
        "delete_item" => delete_item(s, &read::<Id>(a)?.id).await,
        "generate_image" => generate_image(s, read(a)?).await,
        "list_image_models" => list_image_models(s, read(a)?).await,
        "list_video_models" => list_video_models(s).await,
        "generate_video" => generate_video(s, read(a)?).await,
        "check_generation" => check_generation(s, &read::<CheckGeneration>(a)?.id).await,
        "dismiss_generation" => { let id = read::<Dismiss>(a)?.id; s.dismiss_job(&id).await?; Ok(text_result(&json!({ "dismissed": id }))) }
        "list_generations" => list_generations(s, read(a)?).await,
        "create_tag" => { let a: CreateTag = read(a)?; Ok(text_result(&tag_out(&s.add_tag(&a.name, color(a.color)?).await?))) }
        "update_tag" => { let a: UpdateTag = read(a)?; Ok(text_result(&tag_out(&s.update_tag(&a.tag, a.name.as_deref(), color(a.color)?, a.skip).await?))) }
        "create_zone" => {
            let a: CreateZone = read(a)?;
            zone_result(s, &s.add_zone(&a.tag, a.page.as_deref(), [a.x, a.y, a.width, a.height], None).await?).await
        }
        "update_zone" => update_zone(s, read(a)?).await,
        "delete_zone" => { let id = read::<Id>(a)?.id; s.delete_zone(&id).await?; Ok(text_result(&json!({ "deleted": id }))) }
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
        "save_style" => character::save_style(s, read(a)?).await,
        "get_character" => character::get(s, read(a)?).await,
        _ => Err(Error::invalid(format!("unknown tool `{name}`"))),
    }
}

fn color(c: Option<String>) -> Result<Option<TagColor>> {
    c.map(|c| serde_json::from_value(json!(c)).map_err(|_| Error::invalid("unknown colour"))).transpose()
}

fn refs(list: Vec<Value>) -> Result<Vec<RefInput>> {
    list.into_iter().map(|r| match r {
        Value::String(id) => Ok(RefInput { item: id }),
        v => serde_json::from_value(v).map_err(|_| Error::invalid("references are ids of image items on the board — add the image to the board first")),
    }).collect()
}

/// The short form: the assistant already knows what it sent.
async fn item_result(s: &AppState, v: Value) -> Result<Value> {
    Ok(text_result(&brief(s, &v).await))
}

async fn brief(s: &AppState, v: &Value) -> Value {
    present_item(v, &s.tags().await, &s.pages().await, Detail::Brief { text_chars: Some(BRIEF_TEXT) }, true)
}

async fn list_boards(s: &AppState) -> Value {
    text_result(&json!(s.boards().await.iter().map(|b| {
        let mut o = json!({ "name": b.name, "items": b.count });
        if b.open {
            o["open"] = json!(true);
        }
        o
    }).collect::<Vec<_>>()))
}

async fn get_board(s: &AppState) -> Result<Value> {
    Ok(text_result(&s.read(|b| Ok(present_board(b))).await?))
}

async fn get_page(s: &AppState, a: GetPage) -> Result<Value> {
    let q = Pick { page: a.page, tag: a.tag, untagged: a.untagged, all: a.all };
    Ok(text_result(&s.read(|b| present_page(b, q, a.full_text)).await?))
}

async fn get_item(s: &AppState, id: &str) -> Result<Value> {
    let v = s.item(id).await?;
    Ok(text_result(&present_item(&v, &s.tags().await, &s.pages().await, Detail::Full, true)))
}

async fn add_from_base64(s: &AppState, a: AddFromBase64) -> Result<Value> {
    let data = a.data.split_once(";base64,").map_or(a.data.as_str(), |(_, d)| d);
    let bytes = B64.decode(data.trim().replace(['\n', '\r', ' '], "")).map_err(|e| Error::invalid(format!("data is not valid base64: {e}")))?;
    let name = a.filename.as_deref().unwrap_or("image");
    item_result(s, s.add_media(&bytes, name, a.at.place(None, a.caption), None).await?).await
}

async fn update_item(s: &AppState, a: UpdateItem) -> Result<Value> {
    let priority = a.priority.map(|p| serde_json::from_value(json!(p)).map_err(|_| Error::invalid("priority must be disabled or default"))).transpose()?;
    let tags = match a.tags {
        Some(names) => Some(s.tag_ids_for(&names).await?),
        None => None,
    };
    let patch = ItemPatch {
        priority, tags, x: a.at.x, y: a.at.y, w: a.at.width, z: a.z, font: a.font_size,
        caption: a.caption, text: a.text, page: a.at.page, zone: a.at.zone,
    };
    item_result(s, s.update(&a.id, patch, a.bring_to_front).await?).await
}

async fn show_on_page(s: &AppState, a: ShowOnPage) -> Result<Value> {
    let place = crate::board::Place { x: a.x, y: a.y, w: a.width, font: a.font_size, caption: None, page: Some(a.page), zone: a.zone };
    item_result(s, s.show_on_page(&a.id, place).await?).await
}

async fn delete_item(s: &AppState, id: &str) -> Result<Value> {
    let gone = s.delete(id).await?;
    let mut out = json!({ "deleted": id });
    if !gone.item.also_on.is_empty() {
        let pages = s.pages().await;
        out["still_on"] = json!(gone.item.also_on.iter().map(|p| page_name(&pages, &p.page)).collect::<Vec<_>>());
    }
    Ok(text_result(&out))
}

async fn generate_image(s: &AppState, a: GenerateImage) -> Result<Value> {
    let place = a.at.place(None, a.caption);
    let body = GenerateBody { prompt: a.prompt, model: a.model, aspect_ratio: a.aspect_ratio, references: refs(a.references)?, wait: None, title: None, place };
    let item = s.generate_image(body).await?;
    let mut out = brief(s, &item).await;
    let g = &item["generation"];
    if let Some(c) = g["cost"].as_f64() {
        out["cost_usd"] = json!(c);
    }
    if let Some(ms) = g["duration_ms"].as_f64() {
        out["seconds"] = json!((ms / 100.0).round() / 10.0);
    }
    Ok(text_result(&out))
}

async fn list_image_models(s: &AppState, a: ListImageModels) -> Result<Value> {
    let find = a.search.unwrap_or_default().to_lowercase();
    Ok(text_result(&json!(s.image_models().await?.iter()
        .filter(|m| m.name.to_lowercase().contains(&find) || m.id.to_lowercase().contains(&find))
        .filter(|m| !a.references || m.max_references > 0)
        .map(|m| {
            let mut o = json!({ "id": m.id, "name": m.name });
            if let Some(p) = &m.price {
                o[if p.varies { "usd_per_image_from" } else { "usd_per_image" }] = json!((p.per_image * 1e5).round() / 1e5);
            }
            if !m.aspect_ratios.is_empty() { o["aspect_ratios"] = json!(m.aspect_ratios.join(" ")); }
            if m.max_references > 0 { o["max_references"] = json!(m.max_references); }
            if m.min_references > 0 { o["min_references"] = json!(m.min_references); }
            o
        }).collect::<Vec<_>>())))
}

async fn list_video_models(s: &AppState) -> Result<Value> {
    Ok(text_result(&json!(s.video_models().await?.iter().map(|m| {
        let mut v = serde_json::to_value(m).unwrap();
        if let Some(o) = v.as_object_mut() {
            o.remove("created");
            o.remove("description");
        }
        v
    }).collect::<Vec<_>>())))
}

async fn generate_video(s: &Shared, a: GenerateVideo) -> Result<Value> {
    let frame = |id: Option<String>| id.map(|item| RefInput { item });
    let body = VideoBody {
        prompt: a.prompt, model: a.model, aspect_ratio: a.aspect_ratio, resolution: a.resolution,
        duration: a.duration.map(|d| d.round() as u32), audio: a.audio,
        first_frame: frame(a.first_frame), last_frame: frame(a.last_frame),
        references: refs(a.references)?, place: a.at.place(None, a.caption),
    };
    // On its own task, so a paid job is recorded even if the caller hangs up.
    let s = s.clone();
    let g = tokio::spawn(async move { s.start_video(body).await }).await.map_err(|e| Error::internal(e.to_string()))??;
    Ok(text_result(&json!({
        "id": g.id, "status": g.status, "model": g.model, "video_seconds": g.seconds,
        "resolution": g.resolution, "aspect_ratio": g.aspect_ratio, "audio": g.audio,
        "note": "It takes a few minutes and lands on the board by itself; check_generation waits for it.",
    })))
}

async fn check_generation(s: &AppState, id: &str) -> Result<Value> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(45);
    loop {
        let rev = s.clock.now();
        let all = s.generations().await?;
        let o = all.generations.iter().find(|o| o.generation.id == id)
            .ok_or_else(|| Error::not_found(format!("there's no generation {id} on this board")))?;
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if o.generation.status != crate::board::GenerationStatus::Running || left.is_zero() {
            return Ok(text_result(&present_generation(o, false, s.video_progress(id))));
        }
        s.clock.changed(rev, left).await;
    }
}

async fn list_generations(s: &AppState, a: ListGenerations) -> Result<Value> {
    let g = s.generations().await?;
    let limit = a.limit.unwrap_or(20).clamp(1, 500) as usize;
    Ok(text_result(&present_generations(&g, limit, a.full_prompts, |id| s.video_progress(id))))
}

async fn update_zone(s: &AppState, a: UpdateZone) -> Result<Value> {
    let patch = ZonePatch { x: a.x, y: a.y, w: a.width, h: a.height, tag: a.tag, move_items: a.move_items, items: None };
    zone_result(s, &s.update_zone(&a.id, patch).await?).await
}

async fn zone_result(s: &AppState, z: &Zone) -> Result<Value> {
    let q = Pick { page: Some(z.page.clone()), tag: Some(z.tag.clone()), ..Default::default() };
    s.read(|b| {
        let found = pick(b, &q)?;
        let mut out = json!({
            "id": z.id, "page": found.page.map(|p| p.name), "tag": found.tag.as_ref().map(|t| &t.name),
            "x": px(&json!(z.x)), "y": px(&json!(z.y)), "width": px(&json!(z.w)), "height": px(&json!(z.h)),
            "items_with_tag": found.items.len(),
        });
        if found.tag.is_some_and(|t| t.skip) {
            out["skip"] = json!(true);
        }
        Ok(text_result(&out))
    }).await
}
