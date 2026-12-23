use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use std::collections::HashSet;

pub fn text(said: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": said }] })
}

pub fn error(msg: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": msg }], "isError": true })
}

pub fn picture(said: &str, bytes: &[u8]) -> Value {
    json!({ "content": [{ "type": "text", "text": said }, { "type": "image", "data": B64.encode(bytes), "mimeType": "image/jpeg" }] })
}

/// Of the items it names.
pub fn numbers(reply: &Value) -> HashSet<u32> {
    let said = reply["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str());
    said.flat_map(|t| t.split('#').skip(1)).filter_map(|t| t[..t.bytes().take_while(u8::is_ascii_digit).count()].parse().ok()).collect()
}

/// One more line of text, after everything else.
pub fn add(reply: &mut Value, said: &str) {
    if let Some(all) = reply["content"].as_array_mut() {
        all.push(json!({ "type": "text", "text": said }));
    }
}
