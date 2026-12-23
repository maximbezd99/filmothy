use super::out::{ItemOut, Placement, TimelineOut, TrashedItem};
use crate::board::{character, timeline::parse};
use crate::board::{Board, Gone, Item, Kind, Stamp, TRASH_DIR, oldest_id};
use std::sync::Arc;

/// What an item's answer depends on besides the item itself.
pub(super) struct Inputs {
    pub text: Option<Arc<str>>,
    pub stamp: Option<Stamp>,
    pub zone_tags: Vec<String>,
    /// (page, id) of the same thing's other places.
    pub others: Vec<(String, String)>,
}

impl Inputs {
    /// `fresh`: its file is looked at again.
    pub fn of(b: &Board, item: &Item, fresh: bool) -> Inputs {
        let text = item.kind.is_words().then(|| if fresh { b.read_text(item) } else { b.kept_text(item) });
        let stamp = if item.kind.is_words() { None } else { b.stamp(item, fresh) };
        let zone_tags = b.zone_tags(item, text.as_deref().unwrap_or_default());
        let others = b.others(item).map(|i| (i.page.clone(), i.id.clone())).collect();
        Inputs { text, stamp, zone_tags, others }
    }

    /// `slim`: as pages get it. Empty `frames` stay: they say the video can't be read.
    pub fn out(self, board: &str, item: &Item, slim: bool) -> ItemOut {
        let placement = |(page, id): &(String, String)| Placement { page: page.clone(), id: id.clone() };
        let original = oldest_id(&item.id, self.others.iter().map(|o| o.1.as_str()))
            .and_then(|id| self.others.iter().find(|o| o.1 == id)).map(placement);
        let shown = if slim { Item { generation: None, frames: item.frames.clone().filter(Vec::is_empty), ..item.clone() } } else { item.clone() };
        let (timeline, timeline_error) = match (item.kind, &self.text) {
            (Kind::Timeline, Some(t)) => match parse(t) {
                Ok(tl) => (Some(TimelineOut { duration: tl.duration(), timeline: tl }), None),
                Err(e) => (None, Some(e.msg)),
            },
            _ => (None, None),
        };
        let (character, character_error) = match (item.kind, &self.text) {
            (Kind::Character, Some(t)) => match character::parse(t) {
                Ok(c) => (Some(c), None),
                Err(e) => (None, Some(e.msg)),
            },
            _ => (None, None),
        };
        ItemOut {
            h: item.height(),
            text: self.text.filter(|_| item.kind == Kind::Text).map(|t| t.to_string()),
            timeline,
            timeline_error,
            character,
            character_error,
            zone_tags: self.zone_tags,
            url: file_url(board, item, self.stamp.map(|s| s.version()).as_deref()),
            generated: slim && item.generation.is_some(),
            generation_id: item.generation.as_ref().filter(|_| slim).map(|g| g.id.clone()),
            also_on: self.others.iter().map(placement).collect(),
            original,
            item: shown,
        }
    }
}

pub fn item_out(b: &Board, item: &Item) -> ItemOut {
    Inputs::of(b, item, true).out(b.id(), item, false)
}

pub fn item_value(b: &Board, item: &Item) -> serde_json::Value {
    serde_json::to_value(item_out(b, item)).expect("an item can be written")
}

/// Its text and address are those of its file in the trash.
pub fn trashed_item(b: &Board, gone: &Gone<Item>) -> TrashedItem {
    let trashed = format!("{TRASH_DIR}/{}", gone.name);
    let mut item = item_out(b, &Item { file: trashed.clone(), ..gone.was.clone() });
    item.item.file = gone.was.file.clone();
    TrashedItem { item, trashed, at: gone.at, until: gone.until() }
}

/// Relative, so it works at whatever address the app is reached.
pub fn file_url(board: &str, item: &Item, version: Option<&str>) -> String {
    let url = files_url(board, &item.file);
    match version {
        Some(v) if !item.kind.is_words() => format!("{url}?v={v}"),
        _ => url,
    }
}

/// `board`: its id.
pub fn files_url(board: &str, rel: &str) -> String {
    format!("/files/{board}/{}", in_address(rel))
}

/// A `/` stays one.
pub fn in_address(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
