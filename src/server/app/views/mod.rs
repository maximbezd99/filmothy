//! Each item's JSON as pages were sent it, and the revision it last changed at, so that a page
//! can be sent just what changed since it last asked.

mod item;
pub mod out;

pub use item::{file_url, files_url, in_address, item_out, item_value, trashed_item};

use crate::board::{Board, Changes};
use item::Inputs;
use out::{BoardOut, JobOut};
use serde_json::value::RawValue;
use std::collections::{BTreeSet, HashMap};

/// Past this many gone items they're forgotten, and pages get the whole board again.
const TOMBSTONES: usize = 5000;

struct Seen {
    json: Box<RawValue>,
    at: u64,
}

pub struct Views {
    /// What changed before this revision isn't known.
    from: u64,
    items: HashMap<String, Seen>,
    /// (revision, id), to find quickly what changed after a revision.
    changed: BTreeSet<(u64, String)>,
    removed: BTreeSet<(u64, String)>,
    removed_at: HashMap<String, u64>,
}

impl Views {
    pub fn new(b: &Board, rev: u64) -> Views {
        let mut v = Views { from: rev, items: HashMap::new(), changed: BTreeSet::new(), removed: BTreeSet::new(), removed_at: HashMap::new() };
        for i in b.items() {
            v.make(b, &i.id, rev);
        }
        v
    }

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

    fn make(&mut self, b: &Board, id: &str, rev: u64) {
        let Some(item) = b.item(id) else { return };
        let json = serde_json::value::to_raw_value(&Inputs::of(b, item, false).out(b.id(), item, true)).expect("an item can be written");
        if let Some(old) = self.items.insert(id.to_string(), Seen { json, at: rev }) {
            self.changed.remove(&(old.at, id.to_string()));
        }
        self.changed.insert((rev, id.to_string()));
        if let Some(at) = self.removed_at.remove(id) {
            self.removed.remove(&(at, id.to_string()));
        }
    }

    /// All of it, or what changed since, if that's known.
    pub fn board(&self, b: &Board, rev: u64, since: Option<u64>, jobs: Vec<JobOut>) -> String {
        let since = since.filter(|s| *s >= self.from);
        let (items, removed) = match since {
            None => (b.items().iter().filter_map(|i| self.items.get(&i.id)).map(|s| &*s.json).collect(), None),
            Some(since) => {
                let after = (since + 1, String::new());
                let mut ids: Vec<(usize, &str)> = self.changed.range(after.clone()..)
                    .filter_map(|(_, id)| Some((b.position(id)?, id.as_str()))).collect();
                ids.sort_unstable();
                let items = ids.into_iter().map(|(_, id)| &*self.items[id].json).collect();
                (items, Some(self.removed.range(after..).map(|(_, id)| id.as_str()).collect()))
            }
        };
        let out = BoardOut {
            id: b.id().to_string(),
            path: b.root().display().to_string(),
            name: b.name(),
            rev,
            items,
            removed,
            tags: b.tags(),
            zones: b.zones(),
            styles: b.styles(),
            pages: b.pages(),
            jobs,
        };
        serde_json::to_string(&out).expect("the board can be written")
    }

    /// JSON, joined by commas.
    pub fn items<'a>(&self, ids: impl Iterator<Item = &'a str>) -> String {
        ids.filter_map(|id| self.items.get(id)).map(|s| s.json.get()).collect::<Vec<_>>().join(",")
    }
}
