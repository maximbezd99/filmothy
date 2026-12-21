//! MCP (Model Context Protocol) server, so AI assistants can view and edit the
//! open board. Two transports:
//!
//! - Streamable HTTP at `POST /mcp` on the running app (stateless, JSON responses)
//! - stdio via `moodboard mcp`, which forwards to a running app or starts one

use crate::board::{GenerationStatus, ItemPatch, Kind, Media, Page, Place, Tag, Zone, ZonePatch};
use crate::ops::{self, ApiError, Pick, Shared};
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
reported as `height`), videos to 400px; text items default to 320px wide with a 28px font. Leave x/y out to place a \
new item to the right of existing content. Higher z is drawn on top.\n\
Use get_board for an overview (pages, tags), get_page to read a page's layout and texts, and \
view_images to actually look at the pictures (for a video: a still from it). To find something by what it shows \
or says, use search: it's much quicker than looking through pages.\n\
Items whose priority is `disabled` are kept on the board but should be ignored. Items can also carry tags \
(user-defined labels with a colour), listed on the board and on each item.\n\
A zone is a rectangle on a page that gives its tag to every item in it (an item is in it when its middle is). \
An item lists its own tags in `tags` and those from zones in `zone_tags`; the latter only change by moving the item or the zone. \
On large pages work with one part at a time: get_page with `tag` gives just that tag's items (and without it, an overview \
of a large page's zones). To add something to a part, pass `zone`, which finds a free spot there. Items with a tag marked \
`skip` (old takes and the like) are left out unless you ask for that tag: leave them alone unless the user means them.\n\
Replies are kept short to save your context: get_page gives a page's items (long texts cut short, \
generated items marked `generated`); get_item gives everything about one item, including how a \
generated one was made.\n\
A board has one or more pages (it starts with one called \"Default\"); every item is on exactly one \
page, and the user sees one page at a time. Pass `page` (a page name) to put new items on a page \
(default: the first page) or to move an item with update_item. To have the same thing on several pages, don't \
add it again: use show_on_page, which adds a reference to it. Such items list their other places in `also_on`, \
and a reference says where its `original` is; text, caption, tags and \
priority are shared between them, place and size are not."
    )
}

// ---------- tool definitions ----------

fn tools() -> Value {
    let pos = json!({
        "x": { "type": "number", "description": "Left edge in canvas px. Omit (with y) to auto-place." },
        "y": { "type": "number", "description": "Top edge in canvas px." },
        "width": { "type": "number", "description": "Width in canvas px." },
        "page": { "type": "string", "description": "Page name (or id). New items: the page to add it to (default: the first page). update_item: move the item to this page." },
        "zone": { "type": "string", "description": "Put it in a free spot in this zone (the zone's tag, or its id), instead of giving x and y." }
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
            "description": "Overview of the open board: its name, its pages (with how many images, videos and texts each holds) and its tags. Tags say if they're marked `skip` (left out unless asked for), pages which zones they have. Use get_page to read a page's items.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "get_page",
            "title": "Get page",
            "description": "The items on one page: id, kind (image/video/text), position, size, stacking order, text, caption, priority and tags. Texts longer than 200 characters are cut short (`text_truncated`); generated items are marked `generated`. Fields at their default (priority, font size) are left out. Use get_item for everything about one item. For a large page that has zones, the answer is an overview of them instead, unless you pass `tag`, `untagged` or `all`. Items with a tag marked `skip` are left out and counted in `left_out`.",
            "inputSchema": { "type": "object", "properties": {
                "page": { "type": "string", "description": "Page name (or id). Default: the first page." },
                "tag": { "type": "string", "description": "Only the items with this tag (their own, or from a zone they're in)." },
                "untagged": { "type": "boolean", "description": "Only the items with no tag, so outside every zone." },
                "all": { "type": "boolean", "description": "Every item, also those with a tag marked `skip`." },
                "full_text": { "type": "boolean", "description": "Include every text in full (default false)." }
            } },
            "annotations": read_only,
        },
        {
            "name": "get_item",
            "title": "Get item",
            "description": "Everything about one item: full text, caption, source link, file, pixel size, and for generated items the generation record (prompt, model, cost, duration).",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
            "annotations": read_only,
        },
        {
            "name": "view_images",
            "title": "View images",
            "description": "Look at images on the open board. Returns the pictures themselves, each labelled with its item id. A video asked for by id comes as its keyframes (stills where its picture changes, with their times); otherwise as one still. Without ids, returns images in reading order (top to bottom).",
            "inputSchema": { "type": "object", "properties": {
                "ids": { "type": "array", "items": { "type": "string" }, "description": "Image or video item ids to view." },
                "page": { "type": "string", "description": "Without ids: only from this page." },
                "tag": { "type": "string", "description": "Without ids: only with this tag (their own, or from a zone they're in)." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Max images to return (default 6). Also the most keyframes shown of a video." }
            } },
            "annotations": read_only,
        },
        {
            "name": "search",
            "title": "Search the board",
            "description": "Find items on the open board by what they show or say, described in words: an image by what's in it, a video by any moment in it (with the time of the moment that matches), a text by what it's about. Works on descriptions, not only exact words (\"a rider falling into wheat at sunset\"). Returns two lists, each best first: `pictures` (images and videos) and `texts`, with item ids, their page and a score (pictures: about 0.2 unrelated to 0.5 very close; texts score higher, so don't compare the two). Look at the top pictures with view_images to be sure: the first isn't always the right one.",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "description": "What to look for." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "How many of each, pictures and texts (default 10)." },
                "page": { "type": "string", "description": "Only items on this page (name or id)." }
            }, "required": ["query"] },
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
            "title": "Add image or video from URL",
            "description": "Download an image or a video file (MP4, MOV) into the board. A link to a web page uses that page's preview image.",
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
                "model": { "type": "string", "description": "OpenRouter model id, e.g. google/gemini-3.1-flash-image. Defaults to the model the user used last. See list_image_models." },
                "aspect_ratio": { "type": "string", "description": "e.g. 1:1, 4:3, 3:4, 16:9, 9:16. Defaults to the model's own choice." },
                "references": {
                    "type": "array",
                    "description": "Reference images for the model to work from (edit, restyle, combine, keep a character consistent…), in order, up to 16. Each is the id of an image item on this board (any page); to use any other image, add it to the board first. The prompt can point at them as @Image1, @Image2… Only some models take references; others reject them with a message.",
                    "items": { "type": "string" }
                },
                "caption": { "type": "string" }
            }), &["prompt"]),
            "annotations": { "openWorldHint": true },
        },
        {
            "name": "list_image_models",
            "title": "List image models",
            "description": "The models generate_image can use: id, name, price per image in USD (`from`: the lowest tier), aspect ratios, and how many reference images each takes (`max_references`; left out: none) or needs.",
            "inputSchema": { "type": "object", "properties": {
                "search": { "type": "string", "description": "Only models with this in their name or id." },
                "references": { "type": "boolean", "description": "Only models that take reference images." }
            } },
            "annotations": { "readOnlyHint": true, "openWorldHint": true },
        },
        {
            "name": "list_video_models",
            "title": "List video models",
            "description": "The models generate_video can use. They differ a lot: each lists the lengths (seconds), \
resolutions and aspect ratios it takes, whether it has sound, whether it takes a first and last frame, how many reference images it takes (and the length or resolutions it's limited to with them), and its price per second, \
in US dollars.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true, "openWorldHint": true },
        },
        {
            "name": "generate_video",
            "title": "Generate video",
            "description": "Start generating a video from a prompt, optionally animating images from the board. \
Returns right away with a generation id; a placeholder shows on the board, and the video replaces it when it's done, \
usually after a few minutes (check_generation waits for it). Billed to the user's OpenRouter account, and much more \
expensive than images (often $0.50 or more each), so generate only what the user asked for, and see list_video_models \
for prices and for what each model accepts. A started video can't be cancelled.",
            "inputSchema": with(json!({
                "prompt": { "type": "string", "description": "What happens in the video: subject, motion, camera, sound." },
                "model": { "type": "string", "description": "Model id from list_video_models. Defaults to the one the user used last." },
                "duration": { "type": "integer", "description": "Length in seconds. Default: 5, or the closest the model has." },
                "resolution": { "type": "string", "description": "e.g. 720p (the default, if the model has it), 1080p." },
                "aspect_ratio": { "type": "string", "description": "e.g. 16:9, 9:16. Default: the closest to the first frame, or 16:9." },
                "audio": { "type": "boolean", "description": "With sound (default true), for models where it's optional." },
                "first_frame": { "type": "string", "description": "Id of an image item the video starts from." },
                "last_frame": { "type": "string", "description": "Id of an image item the video ends on (needs first_frame; not every model)." },
                "references": {
                    "type": "array", "items": { "type": "string" },
                    "description": "Images that guide the video (keep a character, an object or a style) without being a frame of it, in order: ids of image items on the board (add an image to the board first to use it). Point at them in the prompt as @Image1, @Image2… Only for models whose `max_references` is above 0, and not together with first_frame/last_frame."
                },
                "caption": { "type": "string" }
            }), &["prompt"]),
            "annotations": { "openWorldHint": true },
        },
        {
            "name": "check_generation",
            "title": "Check generation",
            "description": "How a video generation is doing. If it's still running, waits up to 45 seconds for it to finish; call again if it's still `running`.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "Generation id, from generate_video or list_generations." }
            }, "required": ["id"] },
            "annotations": read_only,
        },
        {
            "name": "dismiss_generation",
            "title": "Dismiss failed video",
            "description": "Take a failed video's placeholder off the board. It stays in list_generations.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "Generation id." }
            }, "required": ["id"] },
            "annotations": { "idempotentHint": true, "openWorldHint": false },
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
                "caption": { "type": "string", "description": "Caption (images and videos). Empty string removes it." },
                "z": { "type": "integer", "description": "Stacking order; higher is on top." },
                "bring_to_front": { "type": "boolean", "description": "Put the item on top of everything." },
                "priority": { "type": "string", "enum": ["disabled", "default"], "description": "disabled: stays on the board, but to be ignored." },
                "tags": { "type": "array", "items": { "type": "string" }, "description": "Tag names, replacing the item's own tags (not its zone_tags). Tags that don't exist yet are created." }
            }), &["id"]),
            "annotations": { "idempotentHint": true, "openWorldHint": false },
        },
        {
            "name": "show_on_page",
            "title": "Show on another page",
            "description": "Add a reference to an item on one more page, without copying it: the reference has its own id, place and size, while text, caption, tags and priority stay shared. delete_item takes it off one page only. Only the original can be moved to another page (its references keep working).",
            "inputSchema": with(json!({
                "id": { "type": "string", "description": "Item id." },
                "page": { "type": "string", "description": "Page name (or id) to show it on." },
                "width": { "type": "number", "description": "Width in canvas px (default: the same as the original)." },
                "font_size": { "type": "number", "description": "Font size in px (text items; default: the same)." }
            }), &["id", "page"]),
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "create_zone",
            "title": "Create zone",
            "description": "Mark a rectangle on a page as a zone: every item in it (by its middle) gets the zone's tag, for as long as it's there. Several zones can have the same tag, and zones can overlap or lie inside each other.",
            "inputSchema": { "type": "object", "properties": {
                "tag": { "type": "string", "description": "The tag it gives, which is also the zone's name. Created if it doesn't exist yet." },
                "page": { "type": "string", "description": "Page name (or id). Default: the first page." },
                "x": { "type": "number", "description": "Left edge in canvas px." },
                "y": { "type": "number", "description": "Top edge in canvas px." },
                "width": { "type": "number" },
                "height": { "type": "number" }
            }, "required": ["tag", "x", "y", "width", "height"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "update_zone",
            "title": "Update zone",
            "description": "Move or resize a zone, or give it another tag. Items stay where they are unless you pass move_items.",
            "inputSchema": { "type": "object", "properties": {
                "id": { "type": "string", "description": "Zone id (from get_page)." },
                "x": { "type": "number" }, "y": { "type": "number" },
                "width": { "type": "number" }, "height": { "type": "number" },
                "tag": { "type": "string", "description": "Another tag for it. (To rename a tag, use update_tag.)" },
                "move_items": { "type": "boolean", "description": "Move everything in the zone along with it (default false)." }
            }, "required": ["id"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "delete_zone",
            "title": "Delete zone",
            "description": "Remove a zone. The items in it stay, without the zone's tag.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
            "annotations": { "destructiveHint": true, "openWorldHint": false },
        },
        {
            "name": "update_tag",
            "title": "Update tag",
            "description": "Rename or recolour a tag, or mark it `skip`: items with it are then left out of what you read unless you ask for that tag.",
            "inputSchema": { "type": "object", "properties": {
                "tag": { "type": "string", "description": "Current tag name (or id)." },
                "name": { "type": "string", "description": "New name." },
                "color": { "type": "string", "enum": ["gray", "red", "orange", "yellow", "green", "blue", "purple", "pink"] },
                "skip": { "type": "boolean" }
            }, "required": ["tag"] },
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
            "description": "Images and videos generated on the open board, newest first: generation id, item id, status (ok, failed or running), model, aspect ratio, cost in USD, seconds taken, prompt (cut to 120 characters) and errors; plus totals.",
            "inputSchema": { "type": "object", "properties": {
                "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "How many to list (default 20)." },
                "full_prompts": { "type": "boolean", "description": "Show prompts in full (default false)." }
            } },
            "annotations": { "readOnlyHint": true, "openWorldHint": false },
        },
        {
            "name": "delete_item",
            "title": "Delete item",
            "description": "Remove an item from its page. Its file is moved to the board's .trash folder, not erased. If it's on other pages too (`also_on`), it stays there.",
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
fn page_name<'a>(pages: &'a [Page], id: &'a str) -> &'a str {
    pages.iter().find(|p| p.id == id).map_or(id, |p| p.name.as_str())
}

fn present_item(v: &Value, tags: &[Tag], pages: &[Page], detail: Detail, show_page: bool) -> Value {
    let full = detail == Detail::Full;
    let mut out = Map::new();
    out.insert("id".into(), v["id"].clone());
    out.insert("kind".into(), v["kind"].clone());
    if show_page {
        if let Some(p) = v["page"].as_str() {
            out.insert("page".into(), json!(page_name(pages, p)));
        }
    }
    if let Some(also) = v["also_on"].as_array().filter(|a| !a.is_empty()) {
        out.insert("also_on".into(), json!(also.iter().map(|p| json!({
            "page": page_name(pages, p["page"].as_str().unwrap_or_default()), "id": p["id"],
        })).collect::<Vec<_>>()));
    }
    if let Some(o) = v.get("original").filter(|o| !o.is_null()) {
        out.insert("original".into(), json!({ "page": page_name(pages, o["page"].as_str().unwrap_or_default()), "id": o["id"] }));
    }
    for (from, to) in [("x", "x"), ("y", "y"), ("w", "width"), ("h", "height")] {
        if !v[from].is_null() {
            out.insert(to.into(), px(&v[from]));
        }
    }
    if let Some(s) = v["seconds"].as_f64() {
        out.insert("seconds".into(), json!((s * 10.0).round() / 10.0));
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
    for key in ["tags", "zone_tags"] {
        if let Some(ids) = v[key].as_array().filter(|a| !a.is_empty()) {
            let names: Vec<&str> = ids
                .iter()
                .filter_map(|id| tags.iter().find(|t| Some(t.id.as_str()) == id.as_str()).map(|t| t.name.as_str()))
                .collect();
            out.insert(key.into(), json!(names));
        }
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
        // When the picture changes: view_images shows these stills.
        if let Some(f) = v["frames"].as_array().filter(|f| !f.is_empty()) {
            out.insert("keyframes".into(), json!(f.iter().filter_map(|k| k["t"].as_f64()).map(|t| (t * 100.0).round() / 100.0).collect::<Vec<_>>()));
        }
        if let Some(g) = generation {
            let mut g = g.clone();
            if let Some(m) = g.as_object_mut() {
                for k in ["item", "id", "openrouter_id", "width", "height", "job"] {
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
    let zones: Vec<Zone> = serde_json::from_value(v["zones"].clone()).unwrap_or_default();
    let count = |page: &str, kind: &str| items.iter().filter(|i| i["page"] == page && i["kind"] == kind).count();
    let mut out = json!({
        "name": v["name"],
        "path": v["path"],
        "pages": pages.iter().map(|p| {
            let mut o = json!({
                "name": p.name,
                "images": count(&p.id, "image"),
                "videos": count(&p.id, "video"),
                "texts": count(&p.id, "text"),
            });
            let mut names: Vec<&str> = vec![];
            for t in zones.iter().filter(|z| z.page == p.id).filter_map(|z| tags.iter().find(|t| t.id == z.tag)) {
                if !names.contains(&t.name.as_str()) {
                    names.push(&t.name);
                }
            }
            if !names.is_empty() {
                o["zones"] = json!(names);
            }
            o
        }).collect::<Vec<_>>(),
    });
    if !tags.is_empty() {
        out["tags"] = json!(tags.iter().map(tag_out).collect::<Vec<_>>());
    }
    out
}

/// Pages with zones and more items than this are answered with an overview first.
const OVERVIEW_FROM: usize = 100;

/// One page's items for an AI assistant (the first page if none is named), or
/// what's on it, if that's a lot and it has zones to choose from.
fn present_page(v: &Value, mut q: Pick, full_text: bool) -> Result<Value, ApiError> {
    let tags: Vec<Tag> = serde_json::from_value(v["tags"].clone()).unwrap_or_default();
    let pages: Vec<Page> = serde_json::from_value(v["pages"].clone()).unwrap_or_default();
    let zones: Vec<Zone> = serde_json::from_value(v["zones"].clone()).unwrap_or_default();
    if q.page.as_deref().is_none_or(|p| p.trim().is_empty()) {
        q.page = Some(pages.first().ok_or_else(|| ops::not_found("the board has no pages"))?.id.clone());
    }
    let found = ops::pick(v, &q)?;
    let page = found.page.as_ref().unwrap();
    let zones: Vec<&Zone> = zones.iter().filter(|z| z.page == page.id && found.tag.as_ref().is_none_or(|t| t.id == z.tag)).collect();
    let tag_name = |id: &str| tags.iter().find(|t| t.id == id).map_or("", |t| t.name.as_str());
    let zone = |z: &Zone, named: bool| {
        let mut o = json!({ "id": z.id, "x": px(&json!(z.x)), "y": px(&json!(z.y)), "width": px(&json!(z.w)), "height": px(&json!(z.h)) });
        if named {
            o["tag"] = json!(tag_name(&z.tag));
        }
        o
    };
    let mut out = json!({ "page": page.name });
    if let Some(t) = &found.tag {
        out["tag"] = json!(t.name);
    }
    if !zones.is_empty() && found.tag.is_none() && !q.untagged && !q.all && found.items.len() > OVERVIEW_FROM {
        let count = |items: &[Value]| {
            let of = |kind: &str| items.iter().filter(|i| i["kind"] == kind).count();
            json!({ "items": items.len(), "images": of("image"), "videos": of("video"), "texts": of("text") })
        };
        let only = |tag: Option<&Tag>| {
            let q = Pick { page: Some(page.id.clone()), tag: tag.map(|t| t.id.clone()), untagged: tag.is_none(), all: false };
            ops::pick(v, &q).map(|p| p.items)
        };
        let mut rows = vec![];
        for t in &tags {
            let items = only(Some(t))?;
            let own: Vec<Value> = zones.iter().filter(|z| z.tag == t.id).map(|z| zone(z, false)).collect();
            if items.is_empty() && own.is_empty() {
                continue;
            }
            let mut row = json!({ "tag": t.name });
            row.as_object_mut().unwrap().extend(count(&items).as_object().unwrap().clone());
            if !own.is_empty() {
                row["zones"] = json!(own);
            }
            if t.skip {
                row["skip"] = json!(true);
            }
            rows.push(row);
        }
        out["overview"] = json!(format!("This page has {} items, so they're not listed here. Read the part you need: get_page again with `tag` (one of these), \
`untagged: true` (what's outside every zone and has no tag) or `all: true` (everything).", found.items.len()));
        out["tags"] = json!(rows);
        out["untagged"] = count(&only(None)?);
    } else {
        if !zones.is_empty() {
            out["zones"] = json!(zones.iter().map(|z| zone(z, found.tag.is_none())).collect::<Vec<_>>());
        }
        let detail = Detail::Brief { text_chars: (!full_text).then_some(BRIEF_TEXT) };
        out["items"] = json!(found.items.iter().map(|i| {
            let mut i = i.clone();
            // (the tag they were chosen by is said once, at the top)
            if let (Some(t), Some(ids)) = (&found.tag, i["zone_tags"].as_array_mut()) {
                ids.retain(|id| *id != t.id);
            }
            present_item(&i, &tags, &pages, detail, false)
        }).collect::<Vec<_>>());
    }
    if !found.left_out.is_empty() {
        out["left_out"] = json!(found.left_out.iter().map(|(t, n)| json!({ "tag": t.name, "items": n })).collect::<Vec<_>>());
    }
    Ok(out)
}

/// A zone as the zone tools answer with it.
async fn zone_result(s: &Shared, z: &Zone) -> Result<Value, ApiError> {
    let q = Pick { page: Some(z.page.clone()), tag: Some(z.tag.clone()), ..Default::default() };
    let found = ops::pick(&ops::current(s).await?, &q)?;
    let mut out = json!({
        "id": z.id, "page": found.page.map(|p| p.name), "tag": found.tag.as_ref().map(|t| &t.name),
        "x": px(&json!(z.x)), "y": px(&json!(z.y)), "width": px(&json!(z.w)), "height": px(&json!(z.h)),
        "items_with_tag": found.items.len(),
    });
    if found.tag.is_some_and(|t| t.skip) {
        out["skip"] = json!(true);
    }
    Ok(text_result(&out))
}

/// Which items a tool's arguments ask for.
fn pick_arg(args: &Value) -> Pick {
    let flag = |k: &str| args[k].as_bool().unwrap_or(false);
    Pick {
        page: args["page"].as_str().map(str::to_string),
        tag: args["tag"].as_str().map(str::to_string),
        untagged: flag("untagged"),
        all: flag("all"),
    }
}

/// list_generations: newest first, prompts cut short unless asked for in full.
fn present_generations(g: &ops::GenerationsOut, limit: usize, full_prompts: bool) -> Value {
    let rows: Vec<Value> = g.generations.iter().take(limit).map(|o| present_generation(o, full_prompts)).collect();
    let mut out = json!({
        "count": g.count,
        "failed": g.failed,
        "total_cost_usd": (g.total_cost * 10000.0).round() / 10000.0,
        "generations": rows,
    });
    if g.running > 0 {
        out["running"] = json!(g.running);
    }
    if g.generations.len() > limit {
        out["more"] = json!(format!("showing the newest {limit} of {}; pass a larger limit to see more", g.generations.len()));
    }
    out
}

fn present_generation(o: &ops::GenerationOut, full_prompts: bool) -> Value {
        let x = &o.generation;
        let mut m = Map::new();
        m.insert("id".into(), json!(x.id));
        if x.media == Media::Video {
            m.insert("media".into(), json!("video"));
        }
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
        if let Some(d) = x.seconds {
            m.insert("video_seconds".into(), json!(d));
        }
        if let Some(r) = &x.resolution {
            m.insert("resolution".into(), json!(r));
        }
        // (for one still running: so far)
        let ms = if x.status == GenerationStatus::Running { crate::board::now().saturating_sub(x.started) * 1000 } else { x.duration_ms };
        m.insert("seconds".into(), json!((ms as f64 / 100.0).round() / 10.0));
        if let Some(p) = crate::video::progress(&x.id) {
            m.insert("percent".into(), json!(p));
        }
        let prompt = if full_prompts { x.prompt.clone() } else { cut(&x.prompt, BRIEF_PROMPT).0 };
        m.insert("prompt".into(), json!(prompt));
        if let Some(e) = &x.error {
            m.insert("error".into(), json!(e));
        }
        Value::Object(m)
}

/// A generation by id, waiting a while if it's still running.
async fn check_generation(s: &Shared, id: &str) -> Result<Value, ApiError> {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(45);
    loop {
        let rev = crate::board::rev();
        let all = ops::generations(s).await?;
        let o = all.generations.iter().find(|o| o.generation.id == id)
            .ok_or_else(|| ops::not_found(format!("there's no generation {id} on this board")))?;
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if o.generation.status != GenerationStatus::Running || left.is_zero() {
            return Ok(present_generation(o, false));
        }
        crate::board::changed(rev, left).await;
    }
}

fn text_result(v: &Value) -> Value {
    // Compact: indentation would add about a third to every reply.
    json!({ "content": [{ "type": "text", "text": serde_json::to_string(v).unwrap() }] })
}

fn error_result(msg: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": msg }], "isError": true })
}

fn tag_out(t: &Tag) -> Value {
    let mut o = json!({ "name": t.name, "color": t.color });
    if t.skip {
        o["skip"] = json!(true);
    }
    o
}

fn color_arg(args: &Value) -> Result<Option<crate::board::TagColor>, ApiError> {
    args["color"].as_str().map(|c| serde_json::from_value(json!(c)).map_err(|_| ops::bad("unknown colour"))).transpose()
}

fn place(args: &Value) -> Place {
    Place {
        x: args["x"].as_f64(),
        y: args["y"].as_f64(),
        w: args["width"].as_f64(),
        font: args["font_size"].as_f64(),
        caption: args["caption"].as_str().map(str::to_string),
        page: args["page"].as_str().map(str::to_string),
        zone: args["zone"].as_str().map(str::to_string),
    }
}

/// `references`: ids of image items on the board (or `{ "item": id }`).
fn refs_arg(args: &Value) -> Result<Vec<crate::generate::RefInput>, ApiError> {
    args["references"].as_array().into_iter().flatten().map(|r| match r {
        Value::String(id) => Ok(crate::generate::RefInput { item: id.clone() }),
        v => serde_json::from_value(v.clone()).map_err(|_| ops::bad("references are ids of image items on the board — add the image to the board first")),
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
            pick_arg(args),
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
        "search" => search(s, args).await?,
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
        "list_image_models" => {
            let find = args["search"].as_str().unwrap_or("").to_lowercase();
            let refs = args["references"].as_bool().unwrap_or(false);
            text_result(&json!(crate::generate::models(s).await?.iter()
                .filter(|m| m.name.to_lowercase().contains(&find) || m.id.to_lowercase().contains(&find))
                .filter(|m| !refs || m.max_references > 0)
                .map(|m| {
                    let mut o = json!({ "id": m.id, "name": m.name });
                    if let Some(p) = &m.price {
                        o[if p.varies { "usd_per_image_from" } else { "usd_per_image" }] = json!((p.per_image * 1e5).round() / 1e5);
                    }
                    if !m.aspect_ratios.is_empty() { o["aspect_ratios"] = json!(m.aspect_ratios.join(" ")); }
                    if m.max_references > 0 { o["max_references"] = json!(m.max_references); }
                    if m.min_references > 0 { o["min_references"] = json!(m.min_references); }
                    o
                }).collect::<Vec<_>>()))
        }
        "dismiss_generation" => {
            let id = str_arg(args, "id")?;
            crate::video::dismiss(s, id).await?;
            text_result(&json!({ "dismissed": id }))
        }
        "list_video_models" => text_result(&json!(crate::video::models(s).await?.iter().map(|m| {
            let mut v = serde_json::to_value(m).unwrap();
            if let Some(o) = v.as_object_mut() {
                o.remove("created");
                o.remove("description");
            }
            v
        }).collect::<Vec<_>>())),
        "generate_video" => {
            let frame = |key: &str| args[key].as_str().map(|id| {
                crate::generate::RefInput { item: id.to_string() }
            });
            let text = |key: &str| args[key].as_str().map(str::to_string);
            let body = crate::video::VideoBody {
                prompt: str_arg(args, "prompt")?.to_string(),
                model: text("model"),
                aspect_ratio: text("aspect_ratio"),
                resolution: text("resolution"),
                duration: args["duration"].as_f64().map(|d| d.round() as u32),
                audio: args["audio"].as_bool(),
                first_frame: frame("first_frame"),
                last_frame: frame("last_frame"),
                references: refs_arg(args)?,
                place: place(args),
            };
            // On its own task, so a paid job is recorded even if the caller hangs up.
            let s = s.clone();
            let g = tokio::spawn(async move { crate::video::start(&s, body).await }).await
                .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??;
            text_result(&json!({
                "id": g.id, "status": g.status, "model": g.model, "video_seconds": g.seconds,
                "resolution": g.resolution, "aspect_ratio": g.aspect_ratio, "audio": g.audio,
                "note": "It takes a few minutes and lands on the board by itself; check_generation waits for it.",
            }))
        }
        "check_generation" => text_result(&check_generation(s, str_arg(args, "id")?).await?),
        "list_generations" => {
            let g = ops::generations(s).await?;
            let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 500) as usize;
            text_result(&present_generations(&g, limit, args["full_prompts"].as_bool().unwrap_or(false)))
        }
        "create_tag" => {
            let tag = ops::add_tag(s, str_arg(args, "name")?, color_arg(args)?).await?;
            text_result(&tag_out(&tag))
        }
        "update_tag" => {
            let tag = ops::update_tag(s, str_arg(args, "tag")?, args["name"].as_str(), color_arg(args)?, args["skip"].as_bool()).await?;
            text_result(&tag_out(&tag))
        }
        "create_zone" => {
            let n = |k: &str| args[k].as_f64().ok_or_else(|| ops::bad(format!("missing `{k}`")));
            let at = [n("x")?, n("y")?, n("width")?, n("height")?];
            let z = ops::add_zone(s, str_arg(args, "tag")?, args["page"].as_str(), at, None).await?;
            zone_result(s, &z).await?
        }
        "update_zone" => {
            let patch = ZonePatch {
                x: args["x"].as_f64(),
                y: args["y"].as_f64(),
                w: args["width"].as_f64(),
                h: args["height"].as_f64(),
                tag: args["tag"].as_str().map(str::to_string),
                move_items: args["move_items"].as_bool().unwrap_or(false),
                items: None,
            };
            let z = ops::update_zone(s, str_arg(args, "id")?, patch).await?;
            zone_result(s, &z).await?
        }
        "delete_zone" => {
            let id = str_arg(args, "id")?;
            ops::delete_zone(s, id).await?;
            text_result(&json!({ "deleted": id }))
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
            item_result(s, &ops::add_media(s, &bytes, name, place(args), None).await?).await
        }
        "update_item" => {
            let priority = match args["priority"].as_str() {
                Some(p) => Some(serde_json::from_value(json!(p)).map_err(|_| ops::bad("priority must be disabled or default"))?),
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
                zone: args["zone"].as_str().map(str::to_string),
            };
            let front = args["bring_to_front"].as_bool().unwrap_or(false);
            item_result(s, &ops::update(s, str_arg(args, "id")?, patch, front).await?).await
        }
        "show_on_page" => {
            str_arg(args, "page")?;
            item_result(s, &ops::show_on_page(s, str_arg(args, "id")?, place(args)).await?).await
        }
        "delete_item" => {
            let id = str_arg(args, "id")?;
            let gone = ops::delete(s, id).await?;
            let mut out = json!({ "deleted": id });
            if !gone.item.also_on.is_empty() {
                let pages = ops::pages(s).await;
                out["still_on"] = json!(gone.item.also_on.iter().map(|p| page_name(&pages, &p.page)).collect::<Vec<_>>());
            }
            text_result(&out)
        }
        _ => return Err(ops::bad(format!("unknown tool `{name}`"))),
    })
}

async fn search(s: &Shared, args: &Value) -> Result<Value, ApiError> {
    let limit = args["limit"].as_u64().unwrap_or(10).clamp(1, 50) as usize;
    let found = crate::search::search(s, str_arg(args, "query")?, limit, args["page"].as_str()).await?;
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(|| ApiError(StatusCode::CONFLICT, "no board is open".into()))?;
    let list = |hits: &[crate::search::Hit]| -> Vec<Value> {
        hits.iter().map(|h| {
            let mut o = json!({ "id": h.id, "kind": h.kind, "page": page_name(&b.index.pages, &h.page), "score": h.score });
            if let Some(at) = h.at {
                o["at"] = json!(at);
            }
            if let Some(it) = b.index.items.iter().find(|i| i.id == h.id) {
                let said = if it.kind == Kind::Text { b.read_text(it) } else { it.caption.clone() };
                let (said, _) = cut(said.trim(), 80);
                if !said.is_empty() {
                    o[if it.kind == Kind::Text { "text" } else { "caption" }] = json!(said);
                }
            }
            o
        }).collect()
    };
    let mut out = json!({ "pictures": list(&found.pictures), "texts": list(&found.texts) });
    if found.searchable < found.items {
        out["note"] = json!(match &found.problem {
            Some(p) => format!("only {} of {} items can be searched: {p}", found.searchable, found.items),
            None => format!("{} of {} items can be searched so far (the rest are still being made searchable)", found.searchable, found.items),
        });
    }
    Ok(text_result(&out))
}

async fn view_images(s: &Shared, args: &Value) -> Result<Value, ApiError> {
    let limit = args["limit"].as_u64().unwrap_or(6).clamp(1, 20) as usize;
    let ids: Vec<String> = match args["ids"].as_array() {
        Some(a) => a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        None => ops::image_ids(s, &pick_arg(args)).await?,
    };
    let total = ids.len();
    let by_id = args["ids"].is_array();
    let mut content = vec![];
    for id in ids.into_iter().take(limit) {
        let (item, path) = match ops::image_file(s, &id).await {
            Ok(v) => v,
            Err(e) => {
                content.push(json!({ "type": "text", "text": format!("{id}: {}", e.1) }));
                continue;
            }
        };
        if by_id && item.kind == Kind::Video {
            let frames = ops::keyframe_files(s, &item, limit).await;
            if !frames.is_empty() {
                let all = item.frames.as_ref().map_or(0, Vec::len);
                let mut label = format!("Video {id} at ({:.0}, {:.0}), {:.0}px wide, {:.1}s", item.x, item.y, item.w, item.seconds.unwrap_or(0.0));
                if !item.caption.is_empty() {
                    label += &format!(", caption: \"{}\"", item.caption);
                }
                label += &if all > frames.len() { format!(": {} of its {all} keyframes", frames.len()) } else { format!(": its {all} keyframes") };
                content.push(json!({ "type": "text", "text": label }));
                for (t, path) in frames {
                    let bytes = tokio::fs::read(&path).await?;
                    content.push(json!({ "type": "text", "text": format!("{id} at {t:.2}s") }));
                    content.push(json!({ "type": "image", "data": B64.encode(&bytes), "mimeType": "image/jpeg" }));
                }
                continue;
            }
        }
        let mime = crate::board::mime_for(&path);
        let mut label = format!("{} {id} at ({}, {}), {}px wide", if item.kind == Kind::Video { "Still from video" } else { "Image" }, item.x, item.y, item.w);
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
        content.push(json!({ "type": "text", "text": "There are no images to show." }));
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
