//! MCP (Model Context Protocol) server, so AI assistants can view and edit the
//! open board. Two transports:
//!
//! - Streamable HTTP at `POST /mcp` on the running app (stateless, JSON responses)
//! - stdio via `moodboard mcp`, which forwards to a running app or starts one

use crate::board::{ItemPatch, Place};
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
Use get_board to read the layout and texts, and view_images to actually look at the pictures."
    )
}

// ---------- tool definitions ----------

fn tools() -> Value {
    let pos = json!({
        "x": { "type": "number", "description": "Left edge in canvas px. Omit (with y) to auto-place." },
        "y": { "type": "number", "description": "Top edge in canvas px." },
        "width": { "type": "number", "description": "Width in canvas px." }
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
            "description": "List the user's recent boards (name, folder path, item count, whether it's the open one).",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": read_only,
        },
        {
            "name": "open_board",
            "title": "Open board",
            "description": "Open a board by folder path (as given by list_boards). The user's browser switches to it. A folder that isn't a board yet becomes one.",
            "inputSchema": { "type": "object", "properties": { "path": { "type": "string" } }, "required": ["path"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "create_board",
            "title": "Create board",
            "description": "Create a new, empty board and open it.",
            "inputSchema": { "type": "object", "properties": {
                "name": { "type": "string", "description": "Board name (also its folder name)." },
                "location": { "type": "string", "description": "Parent folder. Defaults to ~/Moodboards." }
            }, "required": ["name"] },
            "annotations": { "openWorldHint": false },
        },
        {
            "name": "get_board",
            "title": "Get board",
            "description": "Read the open board: every item with its id, kind (image/text), position, size, stacking order, text, caption and source link.",
            "inputSchema": { "type": "object", "properties": {} },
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
                "bring_to_front": { "type": "boolean", "description": "Put the item on top of everything." }
            }), &["id"]),
            "annotations": { "idempotentHint": true, "openWorldHint": false },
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

/// Item as presented to the model: friendlier names, no UI-only fields.
fn present_item(v: &Value) -> Value {
    let mut out = Map::new();
    for (from, to) in [
        ("id", "id"), ("kind", "kind"), ("x", "x"), ("y", "y"), ("w", "width"), ("h", "height"),
        ("z", "z"), ("text", "text"), ("font", "font_size"), ("caption", "caption"),
        ("source", "source"), ("file", "file"),
    ] {
        if let Some(val) = v.get(from).filter(|v| !v.is_null()) {
            out.insert(to.into(), val.clone());
        }
    }
    if v["kind"] == "image" {
        if let (Some(iw), Some(ih)) = (v.get("iw"), v.get("ih")) {
            out.insert("pixels".into(), json!(format!("{iw}x{ih}")));
        }
    }
    Value::Object(out)
}

fn present_board(v: &Value) -> Value {
    json!({
        "name": v["name"],
        "path": v["path"],
        "items": v["items"].as_array().map(|a| a.iter().map(present_item).collect::<Vec<_>>()).unwrap_or_default(),
    })
}

fn text_result(v: &Value) -> Value {
    json!({ "content": [{ "type": "text", "text": serde_json::to_string_pretty(v).unwrap() }] })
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
    }
}

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, ApiError> {
    args[key].as_str().ok_or_else(|| ops::bad(format!("missing `{key}`")))
}

async fn call_tool(s: &Shared, name: &str, args: &Value) -> Result<Value, ApiError> {
    Ok(match name {
        "list_boards" => text_result(&ops::boards(s).await),
        "open_board" => text_result(&present_board(&ops::open(s, str_arg(args, "path")?).await?)),
        "create_board" => {
            let b = ops::create(s, str_arg(args, "name")?, args["location"].as_str()).await?;
            text_result(&present_board(&b))
        }
        "get_board" => text_result(&present_board(&ops::current(s).await?)),
        "view_images" => view_images(s, args).await?,
        "add_text" => text_result(&present_item(&ops::add_text(s, str_arg(args, "text")?, place(args)).await?)),
        "add_image_from_url" => {
            text_result(&present_item(&ops::add_image_url(s, str_arg(args, "url")?, place(args)).await?))
        }
        "add_image_from_base64" => {
            let data = str_arg(args, "data")?;
            let data = data.split_once(";base64,").map_or(data, |(_, d)| d);
            let bytes = B64
                .decode(data.trim().replace(['\n', '\r', ' '], ""))
                .map_err(|e| ops::bad(format!("data is not valid base64: {e}")))?;
            let name = args["filename"].as_str().unwrap_or("image");
            text_result(&present_item(&ops::add_image(s, &bytes, name, place(args), None).await?))
        }
        "update_item" => {
            let patch = ItemPatch {
                x: args["x"].as_f64(),
                y: args["y"].as_f64(),
                w: args["width"].as_f64(),
                z: args["z"].as_i64(),
                font: args["font_size"].as_f64(),
                caption: args["caption"].as_str().map(str::to_string),
                text: args["text"].as_str().map(str::to_string),
            };
            let front = args["bring_to_front"].as_bool().unwrap_or(false);
            text_result(&present_item(&ops::update(s, str_arg(args, "id")?, patch, front).await?))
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
