//! What pages showing the board were sent: each item as JSON, and the
//! revision it last changed at, so that a page can be sent just what changed
//! since it last asked. Kept up to date from what the board says changed
//! (`Changes`): only those items are made again.

mod item;
pub mod out;

pub use item::{file_url, files_url, item_out, item_value};

use crate::board::{Board, Changes, display_path};
use item::Inputs;
use out::{BoardOut, JobOut};
use serde_json::value::RawValue;
use std::collections::{BTreeSet, HashMap};

/// Gone items are remembered this long; a page further behind gets the whole board.
const TOMBSTONES: usize = 5000;

struct Seen {
    /// The item as pages get it (JSON).
    json: Box<RawValue>,
    /// The revision it was last changed at.
    at: u64,
}

pub struct Views {
    /// Changes before this revision aren't known.
    from: u64,
    items: HashMap<String, Seen>,
    /// (revision, id) of every item, so what changed after a revision is quick to find.
    changed: BTreeSet<(u64, String)>,
    /// Items that are gone: (revision, id), and by id.
    removed: BTreeSet<(u64, String)>,
    removed_at: HashMap<String, u64>,
}

impl Views {
    /// The views of a board just opened, at revision `rev`.
    pub fn new(b: &Board, rev: u64) -> Views {
        let mut v = Views { from: rev, items: HashMap::new(), changed: BTreeSet::new(), removed: BTreeSet::new(), removed_at: HashMap::new() };
        for i in b.items() {
            v.make(b, &i.id, rev);
        }
        v
    }

    /// The board changed (`changes`) at revision `rev`.
    pub fn apply(&mut self, b: &Board, changes: &Changes, rev: u64) {
        for id in &changes.removed {
            if let Some(s) = self.items.remove(id) {
                self.changed.remove(&(s.at, id.clone()));
                self.removed.insert((rev, id.clone()));
                self.removed_at.insert(id.clone(), rev);
            }
        }
        for id in &changes.items {
            self.make(b, id, rev);
        }
        if self.removed.len() > TOMBSTONES {
            self.from = rev;
            self.removed.clear();
            self.removed_at.clear();
        }
    }

    /// Make an item's view again (it's new or changed at `rev`).
    fn make(&mut self, b: &Board, id: &str, rev: u64) {
        let Some(item) = b.item(id) else { return };
        let json = serde_json::value::to_raw_value(&Inputs::of(b, item, false).out(item, true)).expect("an item can be written");
        if let Some(old) = self.items.insert(id.to_string(), Seen { json, at: rev }) {
            self.changed.remove(&(old.at, id.to_string()));
        }
        self.changed.insert((rev, id.to_string()));
        // (one put back isn't gone)
        if let Some(at) = self.removed_at.remove(id) {
            self.removed.remove(&(at, id.to_string()));
        }
    }

    /// The board for the web page, as JSON: all of it, or only what changed
    /// after revision `since` if that's given and known (with `removed`).
    pub fn page(&self, b: &Board, rev: u64, since: Option<u64>, jobs: Vec<JobOut>) -> String {
        let since = since.filter(|s| *s >= self.from && *s <= rev);
        let (items, removed) = match since {
            None => (b.items().iter().filter_map(|i| self.items.get(&i.id)).map(|s| &*s.json).collect(), None),
            Some(since) => {
                let after = (since + 1, String::new());
                let mut ids: Vec<(usize, &str)> = self.changed.range(after.clone()..)
                    .filter_map(|(_, id)| Some((b.position(id)?, id.as_str()))).collect();
                // (in the board's order, as the whole board would be)
                ids.sort_unstable();
                let items = ids.into_iter().map(|(_, id)| &*self.items[id].json).collect();
                (items, Some(self.removed.range(after..).map(|(_, id)| id.as_str()).collect()))
            }
        };
        let out = BoardOut {
            path: display_path(b.root()),
            name: b.name(),
            rev,
            items,
            removed,
            tags: b.tags(),
            zones: b.zones(),
            pages: b.pages(),
            jobs,
        };
        serde_json::to_string(&out).expect("the board can be written")
    }

    /// Some items as the page gets them (JSON, joined by commas).
    pub fn items<'a>(&self, ids: impl Iterator<Item = &'a str>) -> String {
        ids.filter_map(|id| self.items.get(id)).map(|s| s.json.get()).collect::<Vec<_>>().join(",")
    }
}
