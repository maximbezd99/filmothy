//! How things are shown to an assistant: every reply lands in its context
//! window, so they're kept short (names instead of ids, defaults left out,
//! long texts cut), and the full record is one `get_item` away.

use crate::app::{GenerationOut, GenerationsOut, Pick, pick, views::item_value};
use crate::board::{Board, GenerationStatus, Item, Kind, Media, Page, Tag, Zone, display_path, now};
use crate::error::{Error, Result};
use serde_json::{Map, Value, json};

/// How much of an item to show an AI assistant. Every reply lands in its
/// context window, so overviews stay short and the full record is one
/// `get_item` away.
#[derive(Clone, Copy, PartialEq)]
pub enum Detail {
    /// One line of a board overview: texts cut short, no generation record.
    Brief { text_chars: Option<usize> },
    /// Everything about one item (get_item).
    Full,
}

/// Texts in board overviews are cut to this many characters (get_item or
/// `full_text` give all of it).
pub const BRIEF_TEXT: usize = 200;
/// Prompts in list_generations are cut to this many characters.
const BRIEF_PROMPT: usize = 120;

pub fn cut(s: &str, max: usize) -> (String, bool) {
    match s.char_indices().nth(max) {
        Some((i, _)) => (format!("{}…", s[..i].trim_end()), true),
        None => (s.to_string(), false),
    }
}

/// Canvas numbers rounded to whole pixels (fractions only add noise).
pub fn px(v: &Value) -> Value {
    v.as_f64().map_or(Value::Null, |f| json!(f.round() as i64))
}

/// An item for an AI assistant: readable names, tags and pages by name, and
/// defaults and empty values left out.
pub fn page_name<'a>(pages: &'a [Page], id: &'a str) -> &'a str {
    pages.iter().find(|p| p.id == id).map_or(id, |p| p.name.as_str())
}

pub fn present_item(v: &Value, tags: &[Tag], pages: &[Page], detail: Detail, show_page: bool) -> Value {
    let full = detail == Detail::Full;
    let mut out = Map::new();
    out.insert("id".into(), v["id"].clone());
    out.insert("kind".into(), v["kind"].clone());
    places(v, pages, show_page, &mut out);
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
    said(v, detail, &mut out);
    for key in ["tags", "zone_tags"] {
        if let Some(ids) = v[key].as_array().filter(|a| !a.is_empty()) {
            let names: Vec<&str> = ids
                .iter()
                .filter_map(|id| tags.iter().find(|t| Some(t.id.as_str()) == id.as_str()).map(|t| t.name.as_str()))
                .collect();
            out.insert(key.into(), json!(names));
        }
    }
    if full {
        details(v, &mut out);
    } else if v.get("generation").is_some_and(|g| !g.is_null()) || v["generated"].as_bool() == Some(true) {
        out.insert("generated".into(), json!(true));
    }
    Value::Object(out)
}

/// Which page it's on (if `show_page`), and where else it is.
fn places(v: &Value, pages: &[Page], show_page: bool, out: &mut Map<String, Value>) {
    if show_page
        && let Some(p) = v["page"].as_str() {
            out.insert("page".into(), json!(page_name(pages, p)));
        }
    if let Some(also) = v["also_on"].as_array().filter(|a| !a.is_empty()) {
        out.insert("also_on".into(), json!(also.iter().map(|p| json!({
            "page": page_name(pages, p["page"].as_str().unwrap_or_default()), "id": p["id"],
        })).collect::<Vec<_>>()));
    }
    if let Some(o) = v.get("original").filter(|o| !o.is_null()) {
        out.insert("original".into(), json!({ "page": page_name(pages, o["page"].as_str().unwrap_or_default()), "id": o["id"] }));
    }
}

/// What it says: its text (cut short when brief), font size, caption, priority.
fn said(v: &Value, detail: Detail, out: &mut Map<String, Value>) {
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
}

/// What only the full form has: where it came from, its file, pixels,
/// keyframes and how it was made.
fn details(v: &Value, out: &mut Map<String, Value>) {
    let generation = v.get("generation").filter(|g| !g.is_null());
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
}

/// The board for an AI assistant: an overview without items (get_page lists a
/// page's items), so its size doesn't grow with the board.
pub fn present_board(b: &Board) -> Value {
    let (tags, zones) = (b.tags(), b.zones());
    let count = |page: &str, kind: Kind| b.items().iter().filter(|i| i.page == page && i.kind == kind).count();
    let mut out = json!({
        "name": b.name(),
        "path": display_path(b.root()),
        "pages": b.pages().iter().map(|p| {
            let mut o = json!({
                "name": p.name,
                "images": count(&p.id, Kind::Image),
                "videos": count(&p.id, Kind::Video),
                "texts": count(&p.id, Kind::Text),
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
pub fn present_page(b: &Board, mut q: Pick, full_text: bool) -> Result<Value> {
    let (tags, pages) = (b.tags(), b.pages());
    if q.page.as_deref().is_none_or(|p| p.trim().is_empty()) {
        q.page = Some(pages.first().ok_or_else(|| Error::not_found("the board has no pages"))?.id.clone());
    }
    let found = pick(b, &q)?;
    let page = found.page.as_ref().unwrap();
    let zones: Vec<&Zone> = b.zones().iter().filter(|z| z.page == page.id && found.tag.as_ref().is_none_or(|t| t.id == z.tag)).collect();
    let mut out = json!({ "page": page.name });
    if let Some(t) = &found.tag {
        out["tag"] = json!(t.name);
    }
    if !zones.is_empty() && found.tag.is_none() && !q.untagged && !q.all && found.items.len() > OVERVIEW_FROM {
        out["overview"] = json!(format!("This page has {} items, so they're not listed here. Read the part you need: get_page again with `tag` (one of these), \
`untagged: true` (what's outside every zone and has no tag) or `all: true` (everything).", found.items.len()));
        out["tags"] = json!(overview(b, page, &zones)?);
        out["untagged"] = count(&in_page(b, page, None)?);
    } else {
        if !zones.is_empty() {
            out["zones"] = json!(zones.iter().map(|z| zone_out(z, found.tag.is_none().then(|| tag_name(tags, &z.tag)))).collect::<Vec<_>>());
        }
        let detail = Detail::Brief { text_chars: (!full_text).then_some(BRIEF_TEXT) };
        out["items"] = json!(found.items.iter().map(|i| {
            let mut i = item_value(b, i);
            // (the tag they were chosen by is said once, at the top)
            if let (Some(t), Some(ids)) = (&found.tag, i["zone_tags"].as_array_mut()) {
                ids.retain(|id| *id != t.id);
            }
            present_item(&i, tags, pages, detail, false)
        }).collect::<Vec<_>>());
    }
    if !found.left_out.is_empty() {
        out["left_out"] = json!(found.left_out.iter().map(|(t, n)| json!({ "tag": t.name, "items": n })).collect::<Vec<_>>());
    }
    Ok(out)
}

/// A page too large to list: for each tag, how many items have it and its zones.
fn overview(b: &Board, page: &Page, zones: &[&Zone]) -> Result<Vec<Value>> {
    let mut rows = vec![];
    for t in b.tags() {
        let items = in_page(b, page, Some(t))?;
        let own: Vec<Value> = zones.iter().filter(|z| z.tag == t.id).map(|z| zone_out(z, None)).collect();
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
    Ok(rows)
}

/// The items of a page with a tag, or (`None`) with none.
fn in_page<'a>(b: &'a Board, page: &Page, tag: Option<&Tag>) -> Result<Vec<&'a Item>> {
    let q = Pick { page: Some(page.id.clone()), tag: tag.map(|t| t.id.clone()), untagged: tag.is_none(), all: false };
    pick(b, &q).map(|p| p.items)
}

/// How many items, and of each kind.
fn count(items: &[&Item]) -> Value {
    let of = |kind: Kind| items.iter().filter(|i| i.kind == kind).count();
    json!({
        "items": items.len(), "images": of(Kind::Image), "videos": of(Kind::Video), "texts": of(Kind::Text),
        "sounds": of(Kind::Audio), "timelines": of(Kind::Timeline),
    })
}

fn tag_name<'a>(tags: &'a [Tag], id: &str) -> &'a str {
    tags.iter().find(|t| t.id == id).map_or("", |t| t.name.as_str())
}

/// A zone where it is, with its tag's name if that's given.
fn zone_out(z: &Zone, tag: Option<&str>) -> Value {
    let mut o = json!({ "id": z.id, "x": px(&json!(z.x)), "y": px(&json!(z.y)), "width": px(&json!(z.w)), "height": px(&json!(z.h)) });
    if let Some(t) = tag {
        o["tag"] = json!(t);
    }
    o
}

/// list_generations: newest first, prompts cut short unless asked for in full.
pub fn present_generations(g: &GenerationsOut, limit: usize, full_prompts: bool, progress: impl Fn(&str) -> Option<u32>) -> Value {
    let rows: Vec<Value> = g.generations.iter().take(limit).map(|o| present_generation(o, full_prompts, progress(&o.generation.id))).collect();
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

pub fn present_generation(o: &GenerationOut, full_prompts: bool, percent: Option<u32>) -> Value {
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
        let ms = if x.status == GenerationStatus::Running { now().saturating_sub(x.started) * 1000 } else { x.duration_ms };
        m.insert("seconds".into(), json!((ms as f64 / 100.0).round() / 10.0));
        if let Some(p) = percent {
            m.insert("percent".into(), json!(p));
        }
        let prompt = if full_prompts { x.prompt.clone() } else { cut(&x.prompt, BRIEF_PROMPT).0 };
        m.insert("prompt".into(), json!(prompt));
        if let Some(e) = &x.error {
            m.insert("error".into(), json!(e));
        }
        Value::Object(m)
}

pub fn text_result(v: &Value) -> Value {
    // Compact: indentation would add about a third to every reply.
    json!({ "content": [{ "type": "text", "text": serde_json::to_string(v).unwrap() }] })
}

pub fn error_result(msg: &str) -> Value {
    json!({ "content": [{ "type": "text", "text": msg }], "isError": true })
}

pub fn tag_out(t: &Tag) -> Value {
    let mut o = json!({ "name": t.name, "color": t.color });
    if t.skip {
        o["skip"] = json!(true);
    }
    o
}
