//! MCP (Model Context Protocol) server, so AI assistants can view and edit the
//! open board. Two transports:
//!
//! - Streamable HTTP at `POST /mcp` on the running app (stateless, JSON responses)
//! - stdio via `moodboard mcp`, which forwards to a running app or starts one

use crate::board::{ItemPatch, Page, Place, Tag};
use crate::ops::{self, ApiError, Shared};
use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Map, Value, json};

const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_VIEW_BYTES: u64 = 5 * 1024 * 1024;

fn instructions(port: u16) -> String {
    format!(
        "Moodboard is a free-form mood board. The user is looking at the open board live in their \
browser (http://127.0.0.1:{port}); every change you make appears there within a second.\n\
Tools act on the board that is currently open (see open_board / create_board).\n\
Coordinates are canvas pixels at 100% zoom: x grows to the right, y grows downward, and an item's \
x/y is its top-left corner. Images default to 300px wide (their height follows the aspect ratio, \
reported as `height`); text items default to 320px wide with a 28px font. Leave x/y out to place a \
new item to the right of existing content. Higher z is drawn on top.\n\
Use get_board for an overview (pages, tags), get_page to read a page's layout and texts, and \
view_images to actually look at the pictures.\n\
Items have a priority the user sets: `prioritized` items are the key references and should weigh \
most; `disabled` items are kept on the board but should be ignored. Items can also carry tags \
(user-defined labels with a colour), listed on the board and on each item.\n\
Replies are kept short to save your context: get_page gives a page's items (long texts cut short, \
generated images marked `generated`); get_item gives everything about one item, including how a \
generated image was made.\n\
A board has one or more pages (it starts with one called \"Default\"); every item is on exactly one \
page, and the user sees one page at a time. Pass `page` (a page name) to put new items on a page \
(default: the first page) or to move an item with update_item."
    )
}

// ---------- tool definitions ----------

fn tools() -> Value {
    let pos = json!({
        "x": { "type": "number", "description": "Left edge in canvas px. Omit (with y) to auto-place." },
        "y": { "type": "number", "description": "Top edge in canvas px." },
        "width": { "type": "number", "description": "Width in canvas px." },
        "page": { "type": "string", "description": "Page name (or id). New items: the page to add it to (default: the first page). update_item: move the item to this page." }
    });
    let with = |extra: Value, required: &[&str]| {
        let mut props: Map<String, Value> = pos.as_object().unwrap().clone();
        props.extend(extra.as_object().unwrap().clone());
        json!({ "type": "object", "properties": props, "required": required })
    };
    let read_only = json!({ "readOnlyHint": true, "openWorldHint": false });
    json!([
        {
            "name": "list_boards",
            "title": "List boards",
            "description": "List the user's boards (name, item count, whether it's the open one), most recently opened first.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "open_board",
            "title": "Open board",
            "description": "Open a board by name (see list_boards). The user's browser switches to it.",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "create_board",
            "title": "Create board",
            "description": "Create a new, empty board and open it.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Board name." }
            }, "required": ["name"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "rename_board",
            "title": "Rename board",
            "description": "Rename a board.",
            "inputSchema": { "type": "object", "properties": {
                "board": { "type": "string", "description": "Current board name." },
                "name": { "type": "string", "description": "New name." }
            }, "required": ["board", "name"] },
            "annotations": { "idempotentHint": true, "openWorldHint": false },
        },
        {
            "name": "delete_board",
            "title": "Delete board",
            "description": "Delete a whole board with everything on it (its folder is moved to the library's .trash folder, not erased). Only when the user asks for it.",
            "inputSchema": { "type": "object", "properties": {
                "board": { "type": "string", "description": "Board name." }
            }, "required": ["board"] },
            "annotations": { "destructiveHint": true, "openWorldHint": false },
        },
        {
            "name": "get_board",
            "title": "Get board",
            "description": "Overview of the open board: its name, its pages (with how many images and texts each holds) and its tags. Use get_page to read a page's items.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "get_page",
            "title": "Get page",
            "description": "The items on one page: id, kind (image/text), position, size, stacking order, text, caption, priority and tags. Texts longer than 200 characters are cut short (`text_truncated`); generated images are marked `generated`. Fields at their default (priority, font size) are left out. Use get_item for everything about one item.",
            "inputSchema": { "type": "object", "properties": {
                "page": { "type": "string", "description": "Page name (or id). Default: the first page." },
                "full_text": { "type": "boolean", "description": "Include every text in full (default false)." }
            } },
            "annotations": read_only,
        },
        {
            "name": "get_item",
            "title": "Get item",
            "description": "Everything about one item: full text, caption, source link, file, pixel size, and for generated images the generation record (prompt, model, cost, duration).",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
            "annotations": read_only,
        },
        {
            "name": "view_images",
            "title": "View images",
            "description": "Look at images on the open board. Returns the pictures themselves, each labelled with its item id. Without ids, returns images in reading order (top to bottom).",
            "inputSchema": { "type": "object", "properties": {
                "ids": { "type": "array", "items": { "type": "string" }, "description": "Image item ids to view." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Max images to return (default 6)." }
            } },
            "annotations": read_only,
        },
        {
            "name": "add_text",
            "title": "Add text",
            "description": "Add a text reference (a word, phrase or note) to the board. It's saved as a .md file in the board folder.",
            "inputSchema": with(json!({
                "text": { "type": "string" },
                "font_size": { "type": "number", "description": "Font size in px (default 28)." }
            }), &["text"]),
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "add_image_from_url",
            "title": "Add image from URL",
            "description": "Download an image into the board. A link to a web page uses that page's preview image.",
            "inputSchema": with(json!({
                "url": { "type": "string" },
                "caption": { "type": "string" }
            }), &["url"]),
            "annotations": { "openWorldHint": true },
        },
        {
            "name": "generate_image",
            "title": "Generate image",
            "description": "Generate an image from a text prompt with an OpenRouter image model and add it to the \
board. Needs an OpenRouter API key, which the user sets in the app (Generate button); this is billed to \
their OpenRouter account, so generate only what the user asked for. Can take up to a few minutes.",
            "inputSchema": with(json!({
                "prompt": { "type": "string", "description": "What to generate." },
                "model": { "type": "string", "description": "OpenRouter model id, e.g. google/gemini-3.1-flash-image. Defaults to the model the user used last. Full list: GET /api/images/models." },
                "aspect_ratio": { "type": "string", "description": "e.g. 1:1, 4:3, 3:4, 16:9, 9:16. Defaults to the model's own choice." },
                "references": {
                    "type": "array",
                    "description": "Reference images for the model to work from (edit, restyle, combine, keep a character consistent…), in order, up to 16. Each is an image item id from this board (any page), or an object with one of: item (id), url (http link), data (base64 or data: URL), file (path in the board folder, e.g. a `.refs/…` file from an earlier generation). Only some models take references; others reject them with a message.",
                    "items": { "anyOf": [
                        { "type": "string" },
                        { "type": "object", "properties": {
                            "item": { "type": "string" }, "url": { "type": "string" },
                            "data": { "type": "string" }, "file": { "type": "string" }
                        } }
                    ] }
                },
                "caption": { "type": "string" }
            }), &["prompt"]),
            "annotations": { "openWorldHint": true },
        },
        {
            "name": "add_image_from_base64",
            "title": "Add image from data",
            "description": "Add an image from base64 data (PNG, JPEG, GIF, WebP, AVIF, BMP or SVG). A data: URL is also accepted.",
            "inputSchema": with(json!({
                "data": { "type": "string", "description": "Base64-encoded image bytes or a data: URL." },
                "filename": { "type": "string", "description": "Name hint for the saved file." },
                "caption": { "type": "string" }
            }), &["data"]),
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "update_item",
            "title": "Update item",
            "description": "Move, resize or edit an item. Only the fields you pass change.",
            "inputSchema": with(json!({
                "id": { "type": "string" },
                "text": { "type": "string", "description": "New text (text items)." },
                "font_size": { "type": "number", "description": "Font size in px (text items)." },
                "caption": { "type": "string", "description": "Caption (image items). Empty string removes it." },
                "z": { "type": "integer", "description": "Stacking order; higher is on top." },
                "bring_to_front": { "type": "boolean", "description": "Put the item on top of everything." },
                "priority": { "type": "string", "enum": ["disabled", "default", "prioritized"], "description": "prioritized: a key reference. disabled: to be ignored." },
                "tags": { "type": "array", "items": { "type": "string" }, "description": "Tag names, replacing the item's tags. Tags that don't exist yet are created." }
            }), &["id"]),
            "annotations": { "idempotentHint": true, "openWorldHint": false },
        },
        {
            "name": "create_tag",
            "title": "Create tag",
            "description": "Create a tag on the open board (or get the existing one with that name). Assign tags with update_item.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "color": { "type": "string", "enum": ["gray", "red", "orange", "yellow", "green", "blue", "purple", "pink"] }
                },
                "required": ["name"]
            },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "create_page",
            "title": "Create page",
            "description": "Add a page to the open board.",
            "inputSchema": { "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "rename_page",
            "title": "Rename page",
            "description": "Rename a page of the open board.",
            "inputSchema": { "type": "object", "properties": {
                "page": { "type": "string", "description": "Current page name (or id)." },
                "name": { "type": "string", "description": "New name." }
            }, "required": ["page", "name"] },
            "annotations": { "idempotentHint": true, "openWorldHint": false },
        },
        {
            "name": "delete_page",
            "title": "Delete page",
            "description": "Delete a page and every item on it (files go to the board's .trash folder). A board always keeps at least one page.",
            "inputSchema": { "type": "object", "properties": {
                "page": { "type": "string", "description": "Page name (or id)." }
            }, "required": ["page"] },
            "annotations": { "destructiveHint": true, "openWorldHint": false },
        },
        {
            "name": "list_generations",
            "title": "List generations",
            "description": "Images generated on the open board, newest first: item id, status, model, aspect ratio, cost in USD, seconds taken, prompt (cut to 120 characters) and errors; plus totals.",
            "inputSchema": { "type": "object", "properties": {
                "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "How many to list (default 20)." },
                "full_prompts": { "type": "boolean", "description": "Show prompts in full (default false)." }
            } },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        },
        {
            "name": "delete_item",
            "title": "Delete item",
            "description": "Remove an item from the board. Its file is moved to the board's .trash folder, not erased.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
            "annotations": { "destructiveHint": true, "openWorldHint": false },
        },
    ])
}

// ---------- tool calls ----------

/// How much of an item to show an AI assistant. Every reply lands in its
/// context window, so overviews stay short and the full record is one
/// `get_item` away.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    /// One line of a board overview: texts cut short, no generation record.
    Brief { text_chars: Option<usize> },
    /// Everything about one item (get_item).
    Full,
}

/// Texts in board overviews are cut to this many characters (get_item or
/// `full_text` give all of it).
const BRIEF_TEXT: usize = 200;
/// Prompts in list_generations are cut to this many characters.
const BRIEF_PROMPT: usize = 120;

fn cut(s: &str, max: usize) -> (String, bool) {
    match s.char_indices().nth(max) {
        Some((i, _)) => (format!("{}…", s[..i].trim_end()), true),
        None => (s.to_string(), false),
    }
}

/// Canvas numbers rounded to whole pixels (fractions only add noise).
fn px(v: &Value) -> Value {
    v.as_f64().map_or(Value::Null, |f| json!(f.round() as i64))
}

/// An item for an AI assistant: readable names, tags and pages by name, and
/// defaults and empty values left out.
fn present_item(v: &Value, tags: &[Tag], pages: &[Page], detail: Detail, show_page: bool) -> Value {
    let full = detail == Detail::Full;
    let mut out = Map::new();
    out.insert("id".into(), v["id"].clone());
    out.insert("kind".into(), v["kind"].clone());
    if show_page {
        if let Some(p) = v["page"].as_str() {
            let name = pages.iter().find(|pg| pg.id == p).map_or(p, |pg| pg.name.as_str());
            out.insert("page".into(), json!(name));
        }
    }
    for (from, to) in [("x", "x"), ("y", "y"), ("w", "width"), ("h", "height")] {
        if !v[from].is_null() {
            out.insert(to.into(), px(&v[from]));
        }
    }
    if let Some(z) = v.get("z").filter(|z| !z.is_null()) {
        out.insert("z".into(), z.clone());
    }
    if let Some(t) = v["text"].as_str() {
        match detail {
            Detail::Brief { text_chars: Some(max) } => {
                let (t, cut_short) = cut(t, max);
                out.insert("text".into(), json!(t));
                if cut_short {
                    out.insert("text_truncated".into(), json!(true));
                }
            }
            _ => { out.insert("text".into(), json!(t)); }
        }
    }
    if let Some(f) = v["font"].as_f64().filter(|f| (f - 28.0).abs() > 0.01) {
        out.insert("font_size".into(), json!(f));
    }
    if let Some(c) = v["caption"].as_str().filter(|c| !c.is_empty()) {
        out.insert("caption".into(), json!(c));
    }
    if let Some(p) = v["priority"].as_str().filter(|p| *p != "default") {
        out.insert("priority".into(), json!(p));
    }
    if let Some(ids) = v["tags"].as_array().filter(|a| !a.is_empty()) {
        let names: Vec<&str> = ids
            .iter()
            .filter_map(|id| tags.iter().find(|t| Some(t.id.as_str()) == id.as_str()).map(|t| t.name.as_str()))
            .collect();
        out.insert("tags".into(), json!(names));
    }
    let generation = v.get("generation").filter(|g| !g.is_null());
    if full {
        if let Some(src) = v.get("source").filter(|s| !s.is_null()) {
            out.insert("source".into(), src.clone());
        }
        out.insert("file".into(), v["file"].clone());
        if let (Some(iw), Some(ih)) = (v["iw"].as_u64(), v["ih"].as_u64()) {
            out.insert("pixels".into(), json!(format!("{iw}x{ih}")));
        }
        if let Some(g) = generation {
            let mut g = g.clone();
            if let Some(m) = g.as_object_mut() {
                for k in ["item", "id", "openrouter_id", "width", "height"] {
                    m.remove(k);
                }
            }
            out.insert("generation".into(), g);
        }
    } else if generation.is_some() || v["generated"].as_bool() == Some(true) {
        out.insert("generated".into(), json!(true));
    }
    Value::Object(out)
}

/// The reply to adding or changing an item: the short form (the assistant
/// already knows what it sent).
async fn item_result(s: &Shared, v: &Value) -> Value {
    let brief = Detail::Brief { text_chars: Some(BRIEF_TEXT) };
    text_result(&present_item(v, &ops::tags(s).await, &ops::pages(s).await, brief, true))
}

/// The board for an AI assistant: an overview without items (get_page lists a
/// page's items), so its size doesn't grow with the board.
fn present_board(v: &Value) -> Value {
    let tags: Vec<Tag> = serde_json::from_value(v["tags"].clone()).unwrap_or_default();
    let pages: Vec<Page> = serde_json::from_value(v["pages"].clone()).unwrap_or_default();
    let items = v["items"].as_array().cloned().unwrap_or_default();
    let count = |page: &str, kind: &str| items.iter().filter(|i| i["page"] == page && i["kind"] == kind).count();
    let mut out = json!({
        "name": v["name"],
        "path": v["path"],
        "pages": pages.iter().map(|p| json!({
            "name": p.name,
            "images": count(&p.id, "image"),
            "texts": count(&p.id, "text"),
        })).collect::<Vec<_>>(),
    });
    if !tags.is_empty() {
        out["tags"] = json!(tags.iter().map(|t| json!({ "name": t.name, "color": t.color })).collect::<Vec<_>>());
    }
    out
}

/// One page's items for an AI assistant (the first page if none is named).
fn present_page(v: &Value, page: Option<&str>, full_text: bool) -> Result<Value, ApiError> {
    let tags: Vec<Tag> = serde_json::from_value(v["tags"].clone()).unwrap_or_default();
    let pages: Vec<Page> = serde_json::from_value(v["pages"].clone()).unwrap_or_default();
    let items = v["items"].as_array().cloned().unwrap_or_default();
    let page = match page.map(str::trim).filter(|p| !p.is_empty()) {
        Some(key) => pages.iter().find(|p| p.id == key).or_else(|| pages.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
            .ok_or_else(|| ops::not_found(format!(
                "there's no page called \"{key}\" (pages: {})",
                pages.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")
            )))?,
        None => pages.first().ok_or_else(|| ops::not_found("the board has no pages"))?,
    };
    let detail = Detail::Brief { text_chars: (!full_text).then_some(BRIEF_TEXT) };
    Ok(json!({
        "page": page.name,
        "items": items.iter()
            .filter(|i| i["page"] == page.id.as_str())
            .map(|i| present_item(i, &tags, &pages, detail, false)).collect::<Vec<_>>(),
    }))
}

/// list_generations: newest first, prompts cut short unless asked for in full.
fn present_generations(g: &ops::GenerationsOut, limit: usize, full_prompts: bool) -> Value {
    let rows: Vec<Value> = g.generations.iter().take(limit).map(|o| {
        let x = &o.generation;
        let mut m = Map::new();
        if let Some(id) = x.item.as_ref().filter(|_| o.on_board) {
            m.insert("item".into(), json!(id));
        }
        m.insert("status".into(), json!(x.status));
        m.insert("model".into(), json!(x.model));
        if let Some(a) = &x.aspect_ratio {
            m.insert("aspect_ratio".into(), json!(a));
        }
        if let Some(c) = x.cost {
            m.insert("cost_usd".into(), json!(c));
        }
        m.insert("seconds".into(), json!((x.duration_ms as f64 / 100.0).round() / 10.0));
        let prompt = if full_prompts { x.prompt.clone() } else { cut(&x.prompt, BRIEF_PROMPT).0 };
        m.insert("prompt".into(), json!(prompt));
        if let Some(e) = &x.error {
            m.insert("error".into(), json!(e));
        }
        Value::Object(m)
    }).collect();
    let mut out = json!({
        "count": g.count,
        "failed": g.failed,
        "total_cost_usd": (g.total_cost * 10000.0).round() / 10000.0,
        "generations": rows,
    });
    if g.generations.len() > limit {
        out["more"] = json!(format!("showing the newest {limit} of {}; pass a larger limit to see more", g.generations.len()));
    }
    out
}

fn text_result(v: &Value) -> Value {
    // Compact: indentation would add about a third to every reply.
    json!({ "content": [{ "type": "text", "text": serde_json::to_string(v).unwrap() }] })
}

fn error_result(msg: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": msg }], "isError": true })
}

fn place(args: &Value) -> Place {
    Place {
        x: args["x"].as_f64(),
        y: args["y"].as_f64(),
        w: args["width"].as_f64(),
        font: args["font_size"].as_f64(),
        caption: args["caption"].as_str().map(str::to_string),
        page: args["page"].as_str().map(str::to_string),
    }
}

/// `references`: board item ids, or objects with one of item / url / data / file.
fn refs_arg(args: &Value) -> Result<Vec<crate::generate::RefInput>, ApiError> {
    args["references"].as_array().into_iter().flatten().map(|r| match r {
        Value::String(id) => Ok(crate::generate::RefInput { item: Some(id.clone()), url: None, data: None, file: None }),
        v => serde_json::from_value(v.clone()).map_err(|_| ops::bad("each reference is an item id, or an object with item, url, data or file")),
    }).collect()
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    args[key].as_str().ok_or_else(|| ops::bad(format!("missing `{key}`")))
}

async fn call_tool(s: &Shared, name: &str, args: &Value) -> Result<Value, ApiError> {
    Ok(match name {
        "list_boards" => text_result(&json!(ops::boards(s).await.iter().map(|b| {
            let mut o = json!({ "name": b.name, "items": b.count });
            if b.open {
                o["open"] = json!(true);
            }
            o
        }).collect::<Vec<_>>())),
        "open_board" => text_result(&present_board(&ops::open(s, str_arg(args, "name")?).await?)),
        "create_board" => text_result(&present_board(&ops::create(s, str_arg(args, "name")?).await?)),
        "rename_board" => {
            let b = ops::rename_board(s, str_arg(args, "board")?, str_arg(args, "name")?).await?;
            text_result(&json!({ "board": b.name }))
        }
        "delete_board" => {
            let name = str_arg(args, "board")?;
            ops::delete_board(s, name).await?;
            text_result(&json!({ "deleted": name }))
        }
        "get_board" => text_result(&present_board(&ops::current(s).await?)),
        "get_page" => text_result(&present_page(
            &ops::current(s).await?,
            args["page"].as_str(),
            args["full_text"].as_bool().unwrap_or(false),
        )?),
        "get_item" => {
            let v = ops::item(s, str_arg(args, "id")?).await?;
            text_result(&present_item(&v, &ops::tags(s).await, &ops::pages(s).await, Detail::Full, true))
        }
        "create_page" => {
            let p = ops::add_page(s, str_arg(args, "name")?).await?;
            text_result(&json!({ "page": p.name }))
        }
        "rename_page" => {
            let p = ops::rename_page(s, str_arg(args, "page")?, str_arg(args, "name")?).await?;
            text_result(&json!({ "page": p.name }))
        }
        "delete_page" => {
            let n = ops::delete_page(s, str_arg(args, "page")?).await?;
            text_result(&json!({ "deleted": true, "removed_items": n }))
        }
        "view_images" => view_images(s, args).await?,
        "add_text" => item_result(s, &ops::add_text(s, str_arg(args, "text")?, place(args)).await?).await,
        "generate_image" => {
            let item = crate::generate::generate(
                s,
                str_arg(args, "prompt")?,
                args["model"].as_str(),
                args["aspect_ratio"].as_str(),
                &refs_arg(args)?,
                place(args),
            )
            .await?;
            // The short form, plus what it cost (the assistant wrote the prompt itself).
            let mut out = present_item(&item, &ops::tags(s).await, &ops::pages(s).await, Detail::Brief { text_chars: Some(BRIEF_TEXT) }, true);
            let g = &item["generation"];
            if let Some(c) = g["cost"].as_f64() {
                out["cost_usd"] = json!(c);
            }
            if let Some(ms) = g["duration_ms"].as_f64() {
                out["seconds"] = json!((ms / 100.0).round() / 10.0);
            }
            text_result(&out)
        }
        "list_generations" => {
            let g = ops::generations(s).await?;
            let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 500) as usize;
            text_result(&present_generations(&g, limit, args["full_prompts"].as_bool().unwrap_or(false)))
        }
        "create_tag" => {
            let color = match args["color"].as_str() {
                Some(c) => Some(serde_json::from_value(json!(c)).map_err(|_| ops::bad("unknown colour"))?),
                None => None,
            };
            let tag = ops::add_tag(s, str_arg(args, "name")?, color).await?;
            text_result(&json!({ "name": tag.name, "color": tag.color }))
        }
        "add_image_from_url" => {
            item_result(s, &ops::add_image_url(s, str_arg(args, "url")?, place(args)).await?).await
        }
        "add_image_from_base64" => {
            let data = str_arg(args, "data")?;
            let data = data.split_once(";base64,").map_or(data, |(_, d)| d);
            let bytes = B64
                .decode(data.trim().replace(['\n', '\r', ' '], ""))
                .map_err(|e| ops::bad(format!("data is not valid base64: {e}")))?;
            let name = args["filename"].as_str().unwrap_or("image");
            item_result(s, &ops::add_image(s, &bytes, name, place(args), None).await?).await
        }
        "update_item" => {
            let priority = match args["priority"].as_str() {
                Some(p) => Some(serde_json::from_value(json!(p)).map_err(|_| ops::bad("priority must be disabled, default or prioritized"))?),
                None => None,
            };
            let tags = match args["tags"].as_array() {
                Some(names) => {
                    let names: Vec<String> = names.iter().filter_map(|n| n.as_str().map(str::to_string)).collect();
                    Some(ops::tag_ids_for(s, &names).await?)
                }
                None => None,
            };
            let patch = ItemPatch {
                priority,
                tags,
                x: args["x"].as_f64(),
                y: args["y"].as_f64(),
                w: args["width"].as_f64(),
                z: args["z"].as_i64(),
                font: args["font_size"].as_f64(),
                caption: args["caption"].as_str().map(str::to_string),
                text: args["text"].as_str().map(str::to_string),
                page: args["page"].as_str().map(str::to_string),
            };
            let front = args["bring_to_front"].as_bool().unwrap_or(false);
            item_result(s, &ops::update(s, str_arg(args, "id")?, patch, front).await?).await
        }
        "delete_item" => {
            let id = str_arg(args, "id")?;
            ops::delete(s, id).await?;
            text_result(&json!({ "deleted": id }))
        }
        _ => return Err(ops::bad(format!("unknown tool `{name}`"))),
    })
}

async fn view_images(s: &Shared, args: &Value) -> Result<Value, ApiError> {
    let limit = args["limit"].as_u64().unwrap_or(6).clamp(1, 20) as usize;
    let ids: Vec<String> = match args["ids"].as_array() {
        Some(a) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        None => ops::image_ids(s).await?,
    };
    let total = ids.len();
    let mut content = vec![];
    for id in ids.into_iter().take(limit) {
        let (item, path) = match ops::image_file(s, &id).await {
            Ok(v) => v,
            Err(e) => {
                content.push(json!({ "type": "text", "text": format!("{id}: {}", e.1) }));
                continue;
            }
        };
        let mime = crate::board::mime_for(&path);
        let mut label = format!("Image {id} at ({}, {}), {}px wide", item.x, item.y, item.w);
        if !item.caption.is_empty() {
            label += &format!(", caption: \"{}\"", item.caption);
        }
        let supported = matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp");
        let size = tokio::fs::metadata(&path).await.map(|m| m.len()).unwrap_or(0);
        if !supported || size > MAX_VIEW_BYTES {
            let why = if supported { "too large to send" } else { "a format that can't be shown here" };
            content.push(json!({ "type": "text", "text": format!("{label} — {why} ({mime}, {} KB)", size / 1024) }));
            continue;
        }
        let bytes = tokio::fs::read(&path).await?;
        content.push(json!({ "type": "text", "text": label }));
        content.push(json!({ "type": "image", "data": B64.encode(&bytes), "mimeType": mime }));
    }
    if total > limit {
        content.push(json!({ "type": "text", "text": format!("Showing {limit} of {total} images. Pass ids or a higher limit to see more.") }));
    }
    if content.is_empty() {
        content.push(json!({ "type": "text", "text": "There are no images on this board." }));
    }
    Ok(json!({ "content": content }))
}

// ---------- JSON-RPC ----------

/// Handle one JSON-RPC message (or a batch). Returns None for notifications.
pub async fn handle(s: &Shared, msg: Value) -> Option<Value> {
    if let Value::Array(batch) = msg {
        let mut out = vec![];
        for m in batch {
            if let Some(r) = Box::pin(handle(s, m)).await {
                out.push(r);
            }
        }
        return (!out.is_empty()).then_some(Value::Array(out));
    }
    let id = msg.get("id").cloned().filter(|v| !v.is_null());
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        // A response from the client, or garbage.
        return id.map(|id| rpc_error(id, -32600, "Invalid request"));
    };
    let id = id?; // notifications (e.g. notifications/initialized) get no reply
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            let requested = params["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOL_VERSIONS.iter().find(|v| **v == requested).unwrap_or(&PROTOCOL_VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "moodboard", "title": "Moodboard", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions(s.port),
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match call_tool(s, name, &args).await {
                Ok(v) => v,
                Err(e) => error_result(&e.1),
            }
        }
        _ => return Some(rpc_error(id, -32601, &format!("Method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

// ---------- HTTP transport ----------

pub async fn http_post(State(s): State<Shared>, body: Bytes) -> Response {
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            let err = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } });
            return (StatusCode::BAD_REQUEST, Json(err)).into_response();
        }
    };
    match handle(&s, msg).await {
        Some(reply) => Json(reply).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// We don't offer a server-to-client event stream.
pub async fn http_other() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

// ---------- stdio transport ----------

/// Speak MCP over stdin/stdout. Forwards to an already running app on `port`,
/// or runs the app inside this process.
pub async fn stdio(port: u16) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    enum Target {
        Remote(reqwest::Client, String),
        Local(Shared),
    }
    let target = if crate::is_running(port).await {
        eprintln!("moodboard mcp: using the app already running on port {port}");
        Target::Remote(reqwest::Client::new(), format!("http://127.0.0.1:{port}/mcp"))
    } else {
        Target::Local(crate::start_server(port, None, false).await)
    };

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let reply: Option<String> = match &target {
            Target::Local(s) => match serde_json::from_str::<Value>(&line) {
                Ok(msg) => handle(s, msg).await.map(|v| v.to_string()),
                Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } }).to_string()),
            },
            Target::Remote(http, url) => {
                let resp = http
                    .post(url)
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .body(line.clone())
                    .send()
                    .await;
                match resp {
                    Ok(r) if r.status() == reqwest::StatusCode::ACCEPTED => None,
                    Ok(r) => r.text().await.ok(),
                    Err(e) => {
                        let id = serde_json::from_str::<Value>(&line).ok().and_then(|m| m.get("id").cloned());
                        id.filter(|v| !v.is_null()).map(|id| {
                            rpc_error(id, -32603, &format!("Moodboard app is not reachable: {e}")).to_string()
                        })
                    }
                }
            }
        };
        if let Some(r) = reply {
            let _ = stdout.write_all(r.as_bytes()).await;
            let _ = stdout.write_all(b"\n").await;
            let _ = stdout.flush().await;
        }
    }
}
