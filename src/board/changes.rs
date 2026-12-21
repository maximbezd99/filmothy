//! What changed on a board since it was last asked: which items (and the rest
//! of what's shown), so that only those are shown again and saved.
//!
//! Every change to a board goes through one of its methods, and each marks
//! what it changed, including what follows from it: the other places of the
//! same thing (they share it), and the items whose zone tags a zone's change
//! may have changed. Files changed outside the app are marked when they're
//! noticed.

use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Changes {
    /// Items added or changed, by id.
    pub items: BTreeSet<String>,
    /// Items removed, by id.
    pub removed: BTreeSet<String>,
    /// The rest of what's shown: tags, zones, pages, generations.
    pub board: bool,
    /// The index file is to be written again (not when only files on disk changed).
    pub index: bool,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.removed.is_empty() && !self.board && !self.index
    }

    pub(super) fn item(&mut self, id: &str) {
        self.removed.remove(id);
        self.items.insert(id.to_string());
    }

    pub(super) fn remove(&mut self, id: &str) {
        self.items.remove(id);
        self.removed.insert(id.to_string());
    }
}
