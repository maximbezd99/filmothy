//! MCP server: over HTTP at `POST /mcp`, or over stdio with `filmothy mcp`.

mod args;
mod calls;
mod change;
mod character;
mod generate;
mod instructions;
mod lines;
mod overview;
mod pictures;
mod read;
mod reply;
mod screens;
mod timeline;
mod tools;

use crate::app::Shared;
use axum::{
    Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::{Value, json};
use instructions::instructions;
use tools::Tool;

const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// Says which assistant is calling: what others changed since it last did is told to it, not what it did itself.
const SESSION: &str = "mcp-session-id";

fn new_session() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    format!("{:032x}", u128::from_ne_bytes(b))
}

/// None for notifications, which get no reply.
pub async fn handle(s: &Shared, session: &str, msg: Value) -> Option<Value> {
    if let Value::Array(batch) = msg {
        let mut out = vec![];
        for m in batch {
            if let Some(r) = Box::pin(handle(s, session, m)).await {
                out.push(r);
            }
        }
        return (!out.is_empty()).then_some(Value::Array(out));
    }
    let id = msg.get("id").cloned().filter(|v| !v.is_null());
    let Some(method) = msg.get("method").and_then(Value::as_str) else {
        return id.map(|id| rpc_error(id, -32600, "Invalid request"));
    };
    let id = id?;
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => {
            s.meet(session);
            let requested = params["protocolVersion"].as_str().unwrap_or("");
            let version = PROTOCOL_VERSIONS.iter().find(|v| **v == requested).unwrap_or(&PROTOCOL_VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "filmothy", "title": "Filmothy", "version": env!("CARGO_PKG_VERSION") },
                "instructions": instructions(s).await,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::all().map(Tool::json).collect::<Vec<_>>() }),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            tool(s, session, name, args).await
        }
        _ => return Some(rpc_error(id, -32601, &format!("Method not found: {method}"))),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// What others changed since its last call, at most, in characters.
const NEWS: usize = 900;

async fn tool(s: &Shared, session: &str, name: &str, mut args: Value) -> Value {
    let board = match tools::take_board(name, &mut args) {
        Ok(board) => board,
        Err(e) => return reply::error(&format!("{}. {}", e.msg, calls::boards_said(s).await)),
    };
    let asked = calls::call(s, name, args);
    let mut out = s.on_behalf(session, board.as_deref(), asked).await.unwrap_or_else(|e| reply::error(&e.msg));
    let Some(board) = board else { return out };
    if let Some((from, news)) = s.meanwhile(session, &board, &reply::numbers(&out)).await {
        let mut said = "Since your last call:".to_string();
        for (n, line) in news.iter().enumerate() {
            if said.len() + line.len() > NEWS {
                said += &format!("\n- … and {} more changes: get_board with since: {from} says all", news.len() - n);
                break;
            }
            said += &format!("\n- {line}");
        }
        reply::add(&mut out, &said);
    }
    out
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

pub fn routes() -> Router<Shared> {
    Router::new().route("/mcp", post(http_post).get(http_other).delete(http_other))
}

pub async fn http_post(State(s): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            let err = json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } });
            return (StatusCode::BAD_REQUEST, Json(err)).into_response();
        }
    };
    // One we didn't give is as good: the app may have been restarted since.
    let given = headers.get(SESSION).and_then(|v| v.to_str().ok()).map(str::to_string);
    let begins = msg["method"] == "initialize";
    let session = if begins { new_session() } else { given.unwrap_or_default() };
    let mut out = match handle(&s, &session, msg).await {
        Some(reply) => Json(reply).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    };
    if begins && let Ok(v) = HeaderValue::from_str(&session) {
        out.headers_mut().insert(SESSION, v);
    }
    out
}

/// We offer no server-to-client stream (GET), and sessions end by themselves (DELETE).
pub async fn http_other() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

pub enum Target {
    Remote(reqwest::Client, String),
    Local(Shared),
}

pub async fn stdio(target: Target) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut stdout = tokio::io::stdout();
    let mut session = new_session();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let reply: Option<String> = match &target {
            Target::Local(s) => match serde_json::from_str::<Value>(&line) {
                Ok(msg) => handle(s, &session, msg).await.map(|v| v.to_string()),
                Err(_) => Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } }).to_string()),
            },
            Target::Remote(http, url) => {
                let resp = http
                    .post(url)
                    .header("content-type", "application/json")
                    .header("accept", "application/json, text/event-stream")
                    .header(SESSION, &session)
                    .body(line.clone())
                    .send()
                    .await;
                match resp {
                    Ok(r) if r.status() == reqwest::StatusCode::ACCEPTED => None,
                    Ok(r) => {
                        if let Some(id) = r.headers().get(SESSION).and_then(|v| v.to_str().ok()) {
                            session = id.to_string();
                        }
                        r.text().await.ok()
                    }
                    Err(e) => {
                        let id = serde_json::from_str::<Value>(&line).ok().and_then(|m| m.get("id").cloned());
                        id.filter(|v| !v.is_null()).map(|id| {
                            rpc_error(id, -32603, &format!("Filmothy app is not reachable: {e}")).to_string()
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
