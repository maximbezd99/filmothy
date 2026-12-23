use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Changes {
    pub items: BTreeSet<String>,
    pub removed: BTreeSet<String>,
    /// Tags, zones, pages or generations.
    pub board: bool,
    /// The index is to be saved: not so when only files on disk changed.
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
