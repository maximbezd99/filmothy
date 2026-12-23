use super::args::{CreateCharacter, Id, SaveStyle, SearchAssets, UpdateCharacter};
use super::present::text_result;
use crate::app::{CharacterPatch, CharacterView, NewCharacter, Shared};
use crate::board::Place;
use crate::board::character::{OwnStyle, StylePatch, category};
use crate::error::Result;
use crate::packs::Pack;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};

/// Pictures sent at once, at most.
const THUMBS: usize = 12;

pub async fn search(s: &Shared, a: SearchAssets) -> Result<Value> {
    let pack = s.packs.first();
    let words: Vec<String> = a.query.iter().flat_map(|q| q.split_whitespace()).map(str::to_lowercase).collect();
    if words.is_empty() && a.category.is_none() {
        return Ok(text_result(&contents(pack, &s.styles().await)));
    }
    if let Some(c) = a.category.as_deref().filter(|c| !pack.groups.iter().any(|g| g.id == *c)) {
        category(pack, c)?;
    }
    let found: Vec<_> = pack.categories.iter()
        .filter(|c| a.category.as_ref().is_none_or(|a| *a == c.id || *a == c.group))
        .flat_map(|c| c.items.iter().map(move |i| (c, i)))
        .filter(|(c, i)| {
            let text = format!("{} {} {} {}", c.label, i.label, i.prompt, i.id).to_lowercase();
            words.iter().all(|w| text.contains(w.as_str()))
        }).collect();
    let limit = a.limit.unwrap_or(40).max(1);
    let rows: Vec<Value> = found.iter().take(limit).map(|(c, i)| {
        let description = i.prompt.replace(" Use the color field for the recolorable part.", "");
        let mut o = json!({ "id": i.id, "category": c.id, "label": i.label, "description": description });
        if let Some(color) = &i.color {
            o["color"] = json!(color.default);
        }
        o
    }).collect();
    let mut out = json!({ "items": rows });
    if found.len() > limit {
        out["more"] = json!(format!("the first {limit} of {}: narrow it down, or pass a larger limit", found.len()));
    }
    let mut answer = text_result(&out);
    if a.thumbnails {
        let content = answer["content"].as_array_mut().unwrap();
        for (_, i) in found.iter().take(limit.min(THUMBS)) {
            content.push(json!({ "type": "text", "text": i.id }));
            content.push(json!({ "type": "image", "data": B64.encode(s.asset_thumb(&pack.id, &i.id)?), "mimeType": "image/webp" }));
        }
    }
    Ok(answer)
}

fn contents(pack: &Pack, own: &[OwnStyle]) -> Value {
    let groups: Vec<Value> = pack.groups.iter().map(|g| {
        let of = pack.categories.iter().filter(|c| c.group == g.id).map(|c| (c.id.clone(), json!(c.items.len())));
        json!({ "group": g.id, "categories": of.collect::<serde_json::Map<String, Value>>() })
    }).collect();
    let mut styles: Vec<Value> = pack.styles.iter().map(|s| json!({ "style": s.label, "description": s.description })).collect();
    styles.extend(own.iter().filter(|s| !s.removed).map(own_style));
    let formats: Vec<Value> = pack.formats.iter()
        .map(|f| json!({ "format": f.id, "description": f.description, "aspect_ratio": f.aspect_ratio })).collect();
    let colors: Vec<&String> = pack.colors.iter().map(|c| &c.name).collect();
    json!({ "styles": styles, "formats": formats, "groups": groups, "colors": colors })
}

fn own_style(s: &OwnStyle) -> Value {
    json!({ "style": s.name, "description": s.description, "own": true })
}

fn said(v: &CharacterView) -> Value {
    let mut o = json!({
        "id": v.id, "name": v.name, "style": v.style_name, "format": v.character.format,
        "traits": v.said.iter().map(|t| {
            let mut o = json!({ "category": t.category, "item": t.item, "label": t.label });
            if let Some(c) = &t.color { o["color"] = json!(c); }
            o
        }).collect::<Vec<_>>(),
        "prompt": v.prompt, "aspect_ratio": v.aspect_ratio,
    });
    if !v.character.note.is_empty() { o["note"] = json!(v.character.note); }
    if !v.did.is_empty() { o["did"] = json!(v.did); }
    if !v.missing.is_empty() { o["missing"] = json!(v.missing); }
    o
}

pub async fn create(s: &Shared, a: CreateCharacter) -> Result<Value> {
    let place = Place { x: a.x, y: a.y, page: a.page, zone: a.zone, ..Default::default() };
    let choices = CharacterPatch { style: a.style, format: a.format, note: a.note, traits: a.traits, clear: false, random: a.random };
    let item = s.create_character(NewCharacter { name: a.name, choices, bare: false, place }).await?;
    let mut o = said(&s.character_view(item["id"].as_str().unwrap_or_default()).await?);
    for k in ["x", "y", "page"] {
        o[k] = item[k].clone();
    }
    Ok(text_result(&o))
}

pub async fn update(s: &Shared, a: UpdateCharacter) -> Result<Value> {
    let patch = CharacterPatch { style: a.style, format: a.format, note: a.note, traits: a.traits, clear: a.clear, random: a.random };
    Ok(text_result(&said(&s.update_character(&a.id, patch).await?)))
}

pub async fn get(s: &Shared, a: Id) -> Result<Value> {
    let v = s.character_view(&a.id).await?;
    let mut o = said(&v);
    o["references"] = json!(v.said.iter().map(|t| &t.image).collect::<Vec<_>>());
    Ok(text_result(&o))
}

pub async fn save_style(s: &Shared, a: SaveStyle) -> Result<Value> {
    let style = match a.style {
        Some(key) => s.update_style(&key, StylePatch { name: a.name, description: a.description, removed: None }).await?,
        None => s.add_style(&a.name.unwrap_or_default(), &a.description.unwrap_or_default()).await?,
    };
    Ok(text_result(&own_style(&style)))
}
