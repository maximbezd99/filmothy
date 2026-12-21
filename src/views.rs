//! What's kept so that a large board is quick to save and to show: the index
//! file as last written, and each item as pages were last sent it. Both are
//! found again by comparing with the board as it is now, so they notice every
//! change, wherever it came from; only what changed is made again.

use crate::board::{self, Board, Item, Kind, Zone};
use crate::ops::{BoardOut, ItemOut, Placement};
use serde_json::value::RawValue;
use std::{collections::HashMap, hash::BuildHasherDefault, sync::Arc};

/// A map with a quick hash (FxHash): what's looked up here is many short
/// strings, every time the board changes.
pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

#[derive(Default)]
pub struct Fx(u64);

impl std::hash::Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        let mut add = |w: u64| self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            add(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            add(u64::from_le_bytes(last));
        }
    }
    fn write_u8(&mut self, b: u8) {
        self.write(&[b]);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

// ---------- what pages are sent ----------

/// Everything an item's part of the board depends on besides the item itself.
#[derive(PartialEq)]
struct Inputs {
    text: Option<Arc<str>>,
    stamp: Option<board::Stamp>,
    zone_tags: Vec<String>,
    /// The same thing's other places: (page, id).
    others: Vec<(String, String)>,
}

struct Seen {
    item: Item,
    inputs: Inputs,
    /// The item as pages get it (JSON).
    json: Box<RawValue>,
    /// The revision it was first sent like this at.
    at: u64,
    /// The revision it was last seen on the board at.
    seen: u64,
}

/// What was sent last of each item, and since when, so that pages showing the
/// board can be sent just what changed.
#[derive(Default)]
pub struct Views {
    /// The revision of the board this was last brought up to date with (0: never).
    rev: u64,
    /// Changes before this revision aren't known.
    from: u64,
    items: Map<String, Seen>,
    /// Items that are gone, and since which revision.
    removed: Vec<(String, u64)>,
    /// The zones the items' `zone_tags` were found with.
    zones: Vec<Zone>,
}

/// The tags an item gets from `zones` (those on its page), into `out`.
fn zone_tags<'a>(item: &Item, text: &str, zones: &[&'a Zone], out: &mut Vec<&'a str>) {
    out.clear();
    let at = Board::middle(item, text);
    for z in zones.iter().filter(|z| z.has(at)) {
        if !out.contains(&z.tag.as_str()) {
            out.push(&z.tag);
        }
    }
}

/// An item as the page gets it: without its generation record (`generated`
/// instead) or its keyframes (unless it has none: then it can't be read).
fn page_item(item: &Item, inputs: &Inputs) -> Box<RawValue> {
    let placement = |(page, id): &(String, String)| Placement { page: page.clone(), id: id.clone() };
    let original = board::oldest_id(&item.id, inputs.others.iter().map(|o| o.1.as_str())).and_then(|id| inputs.others.iter().find(|o| o.1 == id)).map(placement);
    let slim = Item { generation: None, frames: item.frames.clone().filter(Vec::is_empty), ..item.clone() };
    let out = ItemOut {
        h: item.height(),
        text: inputs.text.as_ref().map(|t| t.to_string()),
        zone_tags: inputs.zone_tags.clone(),
        url: crate::ops::file_url(item, inputs.stamp.map(|s| s.version()).as_deref()),
        generated: item.generation.is_some(),
        also_on: inputs.others.iter().map(placement).collect(),
        original,
        item: slim,
    };
    serde_json::value::to_raw_value(&out).expect("an item can be written")
}

impl Views {
    /// Bring what's known up to date with the board, at revision `rev`.
    fn refresh(&mut self, b: &Board, rev: u64) {
        if self.rev == rev && rev != 0 {
            return;
        }
        if self.rev == 0 {
            self.from = rev;
        }
        self.rev = rev;
        // Things on several pages (most are on one: those need nothing more).
        let mut first: Map<&str, usize> = Map::default();
        first.reserve(b.index.items.len());
        let mut places: Map<&str, Vec<&Item>> = Map::default();
        for (n, i) in b.index.items.iter().enumerate() {
            if let Some(&f) = first.get(i.file.as_str()) {
                places.entry(&i.file).or_insert_with(|| vec![&b.index.items[f]]).push(i);
            } else {
                first.insert(&i.file, n);
            }
        }
        let mut zones: Map<&str, Vec<&Zone>> = Map::default();
        for z in &b.index.zones {
            zones.entry(&z.page).or_default().push(z);
        }
        let same_zones = self.zones == b.index.zones;
        if !same_zones {
            self.zones = b.index.zones.clone();
        }
        let same_text = |a: &Option<Arc<str>>, b: &Option<Arc<str>>| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
            (a, b) => a.is_none() && b.is_none(),
        };
        let mut tags = vec![];
        for (item, (stamp, text)) in b.index.items.iter().zip(b.kept_all()) {
            let stamp = stamp.filter(|_| item.kind != Kind::Text);
            let others = places.get(item.file.as_str()).map_or(&[][..], |p| p).iter().filter(|i| i.id != item.id);
            let found = self.items.get_mut(item.id.as_str());
            // (where it is and what it says decide its zones' tags: with those and the zones as they were, so are they)
            let unmoved = found.as_ref().is_some_and(|s| s.item == *item && same_text(&s.inputs.text, &text));
            let same_tags = unmoved && same_zones;
            if !same_tags {
                match zones.get(item.page.as_str()) {
                    Some(z) => zone_tags(item, text.as_deref().unwrap_or_default(), z, &mut tags),
                    None => tags.clear(),
                }
            }
            let same = |s: &Seen| {
                unmoved && s.inputs.stamp == stamp
                    && (same_tags || s.inputs.zone_tags.iter().map(String::as_str).eq(tags.iter().copied()))
                    && s.inputs.others.iter().map(|(p, i)| (p.as_str(), i.as_str())).eq(others.clone().map(|i| (i.page.as_str(), i.id.as_str())))
            };
            match found {
                Some(s) if same(s) => s.seen = rev,
                found => {
                    // (`tags` is another item's when they weren't looked for again)
                    let zone_tags = match &found {
                        Some(s) if same_tags => s.inputs.zone_tags.clone(),
                        _ => tags.iter().map(|t| t.to_string()).collect(),
                    };
                    let inputs = Inputs {
                        text, stamp, zone_tags,
                        others: others.map(|i| (i.page.clone(), i.id.clone())).collect(),
                    };
                    let seen = Seen { json: page_item(item, &inputs), item: item.clone(), inputs, at: rev, seen: rev };
                    match found {
                        Some(s) => *s = seen,
                        None => { self.items.insert(item.id.clone(), seen); }
                    }
                }
            }
        }
        let removed = &mut self.removed;
        self.items.retain(|id, s| {
            if s.seen != rev {
                removed.push((id.clone(), rev));
            }
            s.seen == rev
        });
        if !removed.is_empty() {
            let items = &self.items;
            removed.retain(|(id, _)| !items.contains_key(id));
        }
        if self.removed.len() > 5000 {
            (self.from, self.removed) = (rev, vec![]);
        }
    }
}

/// The open board for the web page, as JSON: all of it, or only what changed
/// after revision `since` if that's given and known (with `removed`).
pub fn page_view(b: &Board, since: Option<u64>) -> String {
    let rev = board::rev();
    let mut v = b.views.lock().unwrap();
    v.refresh(b, rev);
    let since = since.filter(|s| *s >= v.from && *s <= rev);
    let v = &*v;
    let out = BoardOut {
        path: board::display_path(&b.root),
        name: b.name(),
        rev,
        items: b.index.items.iter().map(|i| &v.items[&i.id]).filter(|s| since.is_none_or(|since| s.at > since)).map(|s| &*s.json).collect(),
        removed: since.map(|s| v.removed.iter().filter(|(_, at)| *at > s).map(|(id, _)| id.as_str()).collect()),
        tags: &b.index.tags,
        zones: &b.index.zones,
        pages: &b.index.pages,
        jobs: crate::ops::jobs(b),
    };
    serde_json::to_string(&out).expect("the board can be written")
}

/// Some items as the page gets them (JSON, joined by commas).
pub fn page_items<'a>(b: &Board, ids: impl Iterator<Item = &'a str>) -> String {
    let mut v = b.views.lock().unwrap();
    v.refresh(b, board::rev());
    ids.filter_map(|id| v.items.get(id)).map(|s| s.json.get()).collect::<Vec<_>>().join(",")
}
