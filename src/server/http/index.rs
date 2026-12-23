//! The API in short: a line for each request and each kind of edit, with what they take.

use axum::{http::header, response::IntoResponse};
use serde_json::Value;
use utoipa::OpenApi;

const HEAD: &str = "Filmothy's REST API in short: every request, with what it takes. `x?` can be left out; so can all that's after a ? in an address. \
In full, with every answer: GET /openapi.json, more than twenty times as long.\n\
Boards are said by id (GET /api/boards lists them), items by number (`n`) or id. Answers are JSON.\n";

const EDITS: &str = "`ops` is a list of these, each with its `op`. `items`: numbers or ids, \"@1\" for what the first edit made, or an object of the \
filters GET /api/boards/{board}/items takes, such as {\"page\": \"Takes\", \"text\": \"S07\"}. `to`: {page?, zone?} a free spot there, {x, y, page?}, \
{below: 412} or {right_of: 412}; gap?: px between. `expect`: how many items it should be, or nothing is done.";

pub async fn index() -> impl IntoResponse {
    let doc = serde_json::to_value(super::openapi::ApiDoc::openapi()).unwrap();
    let requests: Vec<(&String, &String, &Value)> = doc["paths"].as_object().into_iter().flatten()
        .flat_map(|(path, item)| item.as_object().into_iter().flatten().map(move |(method, op)| (path, method, op))).collect();
    let mut out = HEAD.to_string();
    for tag in doc["tags"].as_array().into_iter().flatten() {
        out += &format!("\n{}: {}\n", said(&tag["name"]), said(&tag["description"]));
        for (path, method, op) in requests.iter().filter(|(.., op)| op["tags"].as_array().is_some_and(|t| t.contains(&tag["name"]))) {
            out += &format!("{} {path}{}{}: {}\n", method.to_uppercase(), query(op), body(&doc, op), said(&op["summary"]));
            if path.ends_with("/edits") {
                out += &format!("  {EDITS}\n{}", edits(&doc, "Edit"));
            } else if path.ends_with("/edit") {
                out += &format!("  {}\n{}", one_line(&doc["components"]["schemas"]["Op"]["description"]), edits(&doc, "Op"));
            }
        }
    }
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], out)
}

fn said(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn one_line(v: &Value) -> String {
    said(v).replace('\n', " ")
}

fn query(op: &Value) -> String {
    let names: Vec<&str> = op["parameters"].as_array().into_iter().flatten().filter(|p| p["in"] == "query").map(|p| said(&p["name"])).collect();
    if names.is_empty() { String::new() } else { format!("?{}", names.join("&")) }
}

fn body(doc: &Value, op: &Value) -> String {
    let Some((kind, content)) = op["requestBody"]["content"].as_object().and_then(|c| c.iter().next()) else { return String::new() };
    if kind == "application/json" { format!(" {{{}}}", fields(doc, &content["schema"]).join(", ")) } else { " (the file's bytes)".into() }
}

fn edits(doc: &Value, kind: &str) -> String {
    doc["components"]["schemas"][kind]["oneOf"].as_array().into_iter().flatten().map(|e| {
        let takes: Vec<String> = fields(doc, e).into_iter().filter(|f| f != "op").collect();
        let (op, about) = (said(&e["properties"]["op"]["enum"][0]), one_line(&e["description"]));
        format!("  {op} {{{}}}{}{about}\n", takes.join(", "), if about.is_empty() { "" } else { ": " })
    }).collect()
}

/// Of an object, and of what it's put together from.
fn fields(doc: &Value, schema: &Value) -> Vec<String> {
    let schema = schema["$ref"].as_str().map_or(schema, |r| &doc["components"]["schemas"][r.rsplit('/').next().unwrap_or_default()]);
    let needed = |name: &String| schema["required"].as_array().is_some_and(|r| r.iter().any(|x| x == name));
    let own = schema["properties"].as_object().into_iter().flatten().map(|(name, _)| if needed(name) { name.clone() } else { format!("{name}?") });
    own.chain(schema["allOf"].as_array().into_iter().flatten().flat_map(|part| fields(doc, part))).collect()
}
