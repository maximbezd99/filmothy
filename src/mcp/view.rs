use super::args::{SearchBoard, ViewImages};
use super::present::{cut, page_name, text_result};
use crate::app::{AppState, Hit, Pick};
use crate::board::Kind;
use crate::error::Result;
use crate::media::sniff::mime_for;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};

const MAX_VIEW_BYTES: u64 = 5 * 1024 * 1024;

pub async fn search(s: &AppState, a: SearchBoard) -> Result<Value> {
    let limit = a.limit.unwrap_or(10).clamp(1, 50) as usize;
    let found = s.search(&a.query, limit, a.page.as_deref()).await?;
    s.read(|b| {
        let list = |hits: &[Hit]| -> Vec<Value> {
            hits.iter().map(|h| {
                let mut o = json!({ "id": h.id, "kind": h.kind, "page": page_name(b.pages(), &h.page), "score": h.score });
                if let Some(at) = h.at {
                    o["at"] = json!(at);
                }
                if let Some(it) = b.item(&h.id) {
                    let said = if it.kind == Kind::Text { b.read_text(it).to_string() } else { it.caption.clone() };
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
    }).await
}

pub async fn images(s: &AppState, a: ViewImages) -> Result<Value> {
    let limit = a.limit.unwrap_or(6).clamp(1, 20) as usize;
    let by_id = a.ids.is_some();
    let ids: Vec<String> = match a.ids {
        Some(ids) => ids,
        None => s.image_ids(&Pick { page: a.page, tag: a.tag, untagged: false, all: false }).await?,
    };
    let total = ids.len();
    let mut content = vec![];
    for id in ids.into_iter().take(limit) {
        let (item, path) = match s.image_file(&id).await {
            Ok(v) => v,
            Err(e) => {
                content.push(json!({ "type": "text", "text": format!("{id}: {}", e.msg) }));
                continue;
            }
        };
        if by_id && item.kind == Kind::Video {
            let frames = s.keyframe_files(&item, limit).await;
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
        let mime = mime_for(&path);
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
