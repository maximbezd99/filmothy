//! One item as it's answered with: what's on it, and what follows from the
//! rest of the board (its text, its zones' tags, its other places, its file's
//! version).

use super::out::{ItemOut, Placement, TimelineOut};
use crate::board::timeline::parse;
use crate::board::{Board, Item, Kind, Stamp, oldest_id};
use std::sync::Arc;

/// Everything an item's part of the board depends on besides the item itself.
pub(super) struct Inputs {
    /// What a text or a timeline's file says.
    pub text: Option<Arc<str>>,
    pub stamp: Option<Stamp>,
    pub zone_tags: Vec<String>,
    /// The same thing's other places: (page, id).
    pub others: Vec<(String, String)>,
}

impl Inputs {
    /// As the board knows them now (`fresh`: its file looked at again).
    pub fn of(b: &Board, item: &Item, fresh: bool) -> Inputs {
        let text = item.kind.is_words().then(|| if fresh { b.read_text(item) } else { b.kept_text(item) });
        let stamp = if item.kind.is_words() { None } else { b.stamp(item, fresh) };
        let zone_tags = b.zone_tags(item, text.as_deref().unwrap_or_default());
        let others = b.others(item).map(|i| (i.page.clone(), i.id.clone())).collect();
        Inputs { text, stamp, zone_tags, others }
    }

    /// The item with them, as it's answered with. `slim`: as pages get it,
    /// without its generation record (`generated` instead) or its keyframes
    /// (unless it has none: then it can't be read).
    pub fn out(self, item: &Item, slim: bool) -> ItemOut {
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
        ItemOut {
            h: item.height(),
            text: self.text.filter(|_| item.kind == Kind::Text).map(|t| t.to_string()),
            timeline,
            timeline_error,
            zone_tags: self.zone_tags,
            url: file_url(item, self.stamp.map(|s| s.version()).as_deref()),
            generated: slim && item.generation.is_some(),
            also_on: self.others.iter().map(placement).collect(),
            original,
            item: shown,
        }
    }
}

/// Everything about an item, its file looked at again.
pub fn item_out(b: &Board, item: &Item) -> ItemOut {
    Inputs::of(b, item, true).out(item, false)
}

pub fn item_value(b: &Board, item: &Item) -> serde_json::Value {
    serde_json::to_value(item_out(b, item)).expect("an item can be written")
}

/// URL of an item's file, relative to the server (so it works however the app is
/// reached: localhost, Tailscale, …). `version`: see `Stamp::version`.
pub fn file_url(item: &Item, version: Option<&str>) -> String {
    let url = files_url(&item.file);
    match version {
        Some(v) if !item.kind.is_words() => format!("{url}?v={v}"),
        _ => url,
    }
}

/// The URL of a file in the open board's folder.
pub fn files_url(rel: &str) -> String {
    let mut out = String::from("/files/");
    for byte in rel.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
