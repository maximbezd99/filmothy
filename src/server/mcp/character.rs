use super::args::{CreateCharacter, GetCharacter, SaveStyle, SearchAssets, UpdateCharacter};
use super::reply::text;
use crate::app::{CharacterPatch, CharacterView, NewCharacter, Shared};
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
        return Ok(text(&contents(pack, &s.styles().await)));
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
    if found.is_empty() {
        return Ok(text("No feature has all of those words. Without query and category, search_assets lists the categories."));
    }
    let limit = a.limit.unwrap_or(40).max(1);
    let (mut out, mut under) = (String::new(), "");
    for (c, i) in found.iter().take(limit) {
        if under != c.id {
            out += &format!("{} ({}):\n", c.id, c.label);
            under = &c.id;
        }
        let color = i.color.as_ref().map_or(String::new(), |c| format!(" [color, {} by default]", c.default));
        out += &format!("- {}: {}{color}\n", i.id, i.prompt.replace(" Use the color field for the recolorable part.", ""));
    }
    if found.len() > limit {
        out += &format!("… {} more: narrow it down, or a larger limit", found.len() - limit);
    }
    let mut answer = text(out.trim_end());
    if a.thumbnails {
        let content = answer["content"].as_array_mut().unwrap();
        for (_, i) in found.iter().take(limit.min(THUMBS)) {
            content.push(json!({ "type": "text", "text": i.id }));
            content.push(json!({ "type": "image", "data": B64.encode(s.asset_thumb(&pack.id, &i.id)?), "mimeType": "image/webp" }));
        }
    }
    Ok(answer)
}

fn contents(pack: &Pack, own: &[OwnStyle]) -> String {
    let mut out = "Categories, by group (how many features each has):\n".to_string();
    for g in &pack.groups {
        let of: Vec<String> = pack.categories.iter().filter(|c| c.group == g.id).map(|c| format!("{} {}", c.id, c.items.len())).collect();
        out += &format!("- {}: {}\n", g.id, of.join(", "));
    }
    out += "Styles:\n";
    for s in &pack.styles { out += &format!("- {}: {}\n", s.label, s.description) }
    for s in own.iter().filter(|s| !s.removed) { out += &format!("- {} (the user's own): {}\n", s.name, s.description) }
    out += "Formats, of the sheet:\n";
    for f in &pack.formats { out += &format!("- {} ({}): {}\n", f.id, f.aspect_ratio, f.description) }
    out + &format!("Colours: {}", pack.colors.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "))
}

async fn said(s: &Shared, v: &CharacterView) -> Result<String> {
    let mut out = super::change::rows(s, std::slice::from_ref(&v.id)).await?;
    out += &format!("style {}, format {} ({})\n", v.style_name, v.character.format, v.aspect_ratio);
    for t in &v.said {
        out += &format!("- {}: {}{}\n", t.category, t.item, t.color.as_ref().map_or(String::new(), |c| format!(", {c}")));
    }
    if !v.character.note.is_empty() { out += &format!("note: {}\n", v.character.note) }
    for d in &v.did { out += &format!("Look: {d}\n") }
    if !v.missing.is_empty() { out += &format!("Look: not in the catalogue any more: {}\n", v.missing.join(", ")) }
    Ok(out)
}

pub async fn create(s: &Shared, a: CreateCharacter) -> Result<Value> {
    let choices = CharacterPatch { style: a.style, format: a.format, note: a.note, traits: a.traits, clear: false, random: a.random };
    let item = s.create_character(NewCharacter { name: a.name, choices, bare: false, place: a.to.place(None, None, None) }).await?;
    let v = s.character_view(item["id"].as_str().unwrap_or_default()).await?;
    Ok(text(&(said(s, &v).await? + "Nothing was generated: generate_image with this `character` makes its sheet.")))
}

pub async fn update(s: &Shared, a: UpdateCharacter) -> Result<Value> {
    let patch = CharacterPatch { style: a.style, format: a.format, note: a.note, traits: a.traits, clear: a.clear, random: a.random };
    let id = s.item_id(&a.character).await?;
    Ok(text(said(s, &s.update_character(&id, patch).await?).await?.trim_end()))
}

pub async fn get(s: &Shared, a: GetCharacter) -> Result<Value> {
    let v = s.character_view(&s.item_id(&a.character).await?).await?;
    let mut out = said(s, &v).await?;
    if a.prompt {
        out += &format!("prompt:\n{}\n", v.prompt);
    }
    Ok(text(out.trim_end()))
}

pub async fn save_style(s: &Shared, a: SaveStyle) -> Result<Value> {
    let style = match a.style {
        Some(key) => s.update_style(&key, StylePatch { name: a.name, description: a.description, removed: None }).await?,
        None => s.add_style(&a.name.unwrap_or_default(), &a.description.unwrap_or_default()).await?,
    };
    Ok(text(&format!("the style {}: {}", style.name, style.description)))
}
