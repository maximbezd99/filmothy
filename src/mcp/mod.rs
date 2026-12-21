//! MCP (Model Context Protocol) server, so AI assistants can view and edit the
//! open board. Two transports:
//!
//! - Streamable HTTP at `POST /mcp` on the running app (stateless, JSON responses)
//! - stdio via `moodboard mcp`, which forwards to a running app or runs one

mod args;
mod calls;
mod present;
mod schema;
mod timeline;
mod tools;
mod view;

use crate::app::Shared;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use present::error_result;
use tools::{TOOLS, Tool};

const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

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
priority are shared between them, place and size are not.\n\
Sounds (music, voices) are items too, added like images (add_image_from_url, add_image_from_base64). A timeline \
is a video edit made of items on the board: create_timeline, then edit_timeline to put items on its tracks as clips \
(nothing is copied: a clip names its item). Check your work before rendering: get_timeline says what's where, \
view_timeline shows frames as they'll render, timeline_levels says how loud it is; render_timeline makes the video."
    )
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
        "tools/list" => json!({ "tools": TOOLS.iter().map(Tool::json).collect::<Vec<_>>() }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match calls::call(s, name, args).await {
                Ok(v) => v,
                Err(e) => error_result(&e.msg),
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

/// MCP over HTTP (streamable HTTP, stateless) at `/mcp`.
pub fn routes() -> Router<Shared> {
    Router::new().route("/mcp", post(http_post).get(http_other).delete(http_other))
}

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

/// Who answers MCP spoken over stdin/stdout.
pub enum Target {
    /// An app already running, at this address (`…/mcp`).
    Remote(reqwest::Client, String),
    /// The app, running inside this process.
    Local(Shared),
}

/// Speak MCP over stdin/stdout, to `target`.
pub async fn stdio(target: Target) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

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
