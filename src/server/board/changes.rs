use super::{Gone, Item, Page, Tag, Zone};
use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};

/// An item as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// Without what's only for showing it: keyframes, waveform, how it was generated.
    pub item: Item,
    /// What its file said, if that was changed too, or the item is gone.
    pub text: Option<Arc<str>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Labels {
    pub tags: Vec<Tag>,
    pub zones: Vec<Zone>,
    pub pages: Vec<Page>,
}

/// What was done to a file, to be able to take it back.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Effect {
    Made(String),
    Wrote(String, Arc<str>),
    /// (where it was, its name in the trash)
    Trashed(String, String),
    TookBack(String, Box<Gone<Item>>),
}

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Changes {
    pub items: BTreeSet<String>,
    pub removed: BTreeSet<String>,
    /// Tags, zones, pages or generations.
    pub board: bool,
    /// The index is to be saved: not so when only files on disk changed.
    pub index: bool,
    /// Numbers were given that nothing has now: to be saved, but no change to tell of.
    pub(super) numbers: bool,
    /// The items that were changed themselves, as they were (`None`: not there yet).
    pub was: BTreeMap<String, Option<State>>,
    /// Texts found changed in the folder.
    pub outside: Vec<String>,
    /// The tags, zones and pages as they were, if any changed.
    pub labels: Option<Labels>,
    pub(super) files: Vec<Effect>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.removed.is_empty() && !self.board && !self.index
    }

    pub fn unsaved(&self) -> bool {
        self.index || self.numbers
    }

    pub(super) fn item(&mut self, id: &str) {
        self.removed.remove(id);
        self.items.insert(id.to_string());
    }

    pub(super) fn remove(&mut self, id: &str) {
        self.items.remove(id);
        self.removed.insert(id.to_string());
    }

    /// To be called before `item` changes.
    pub(super) fn before(&mut self, item: &Item) {
        if !self.was.contains_key(&item.id) {
            let item = Item { frames: None, wave: None, generation: None, ..item.clone() };
            self.was.insert(item.id.clone(), Some(State { item, text: None }));
        }
    }

    /// Before what its file says changes, or goes.
    pub(super) fn before_text(&mut self, item: &Item, text: Arc<str>) {
        self.before(item);
        if let Some(Some(s)) = self.was.get_mut(&item.id) {
            s.text.get_or_insert(text);
        }
    }

    pub(super) fn added(&mut self, id: &str) {
        self.was.entry(id.to_string()).or_insert(None);
    }

    /// `earlier`: what had changed before these.
    pub(super) fn merge(&mut self, earlier: Changes) {
        let later = std::mem::replace(self, earlier);
        for id in &later.items { self.item(id) }
        for id in &later.removed { self.remove(id) }
        for (id, was) in later.was { self.was.entry(id).or_insert(was); }
        (self.board, self.index, self.numbers) = (self.board || later.board, self.index || later.index, self.numbers || later.numbers);
        self.files.extend(later.files);
        self.outside.extend(later.outside);
    }
}
