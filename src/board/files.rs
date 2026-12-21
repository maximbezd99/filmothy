//! What's known of a board's files, so that showing the board reads nothing
//! from disk: each file's stamp, and what the texts say. The folder is looked
//! through again now and then (see `scan`), which notices files changed
//! outside the app.

use super::{Board, Item, Kind};
use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::Arc,
    time::UNIX_EPOCH,
};

/// A file's size and modification time: when either changes, so did the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stamp {
    len: u64,
    mtime: u128,
}

impl Stamp {
    pub fn of(meta: &fs::Metadata) -> Stamp {
        let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        Stamp { len: meta.len(), mtime }
    }

    /// Whether the file was written in the last few seconds.
    fn recent(&self) -> bool {
        let now = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        now.saturating_sub(self.mtime) < 3_000_000_000
    }

    /// A short tag that changes whenever the file does (for `?v=` in URLs).
    pub fn version(&self) -> String {
        format!("{:x}{:x}", self.len, self.mtime % (1 << 48))
    }
}

#[derive(Default)]
pub(super) struct Files {
    stamps: HashMap<String, Stamp>,
    texts: HashMap<String, Arc<str>>,
    /// Files found changed since the board last said what changed.
    pub(super) noticed: Vec<String>,
}

impl Files {
    /// An item's file's stamp, and its text if it's a text: as last seen, or
    /// (`fresh`) as it is now.
    fn look(&mut self, root: &Path, item: &Item, fresh: bool) -> (Option<Stamp>, Option<Arc<str>>) {
        let Files { stamps, texts, noticed } = self;
        let is_text = item.kind == Kind::Text;
        let known = stamps.get(&item.file).copied();
        if let Some(s) = known.filter(|_| !fresh) {
            match texts.get(&item.file) {
                Some(t) if is_text => return (Some(s), Some(t.clone())),
                _ if !is_text => return (Some(s), None),
                _ => {}
            }
        }
        let path = root.join(&item.file);
        let Ok(meta) = fs::metadata(&path) else { return (None, None) };
        let stamp = Stamp::of(&meta);
        match known {
            Some(k) if k == stamp => {}
            Some(_) => {
                // (changed outside the app: pages showing it hear of it)
                texts.remove(&item.file);
                stamps.insert(item.file.clone(), stamp);
                noticed.push(item.file.clone());
            }
            None => { stamps.insert(item.file.clone(), stamp); }
        }
        if !is_text {
            return (Some(stamp), None);
        }
        if let Some(t) = texts.get(&item.file) {
            return (Some(stamp), Some(t.clone()));
        }
        // (looked at first: if it changes while it's read, it's read again later)
        let Ok(bytes) = fs::read(&path) else { return (None, None) };
        let text: Arc<str> = Arc::from(String::from_utf8_lossy(&bytes));
        texts.insert(item.file.clone(), text.clone());
        (Some(stamp), Some(text))
    }

    pub(super) fn forget(&mut self, rel: &str) {
        self.stamps.remove(rel);
        self.texts.remove(rel);
    }

    /// The files as they are now (`now`, from a listing of the folder): those
    /// changed outside the app are read again when needed. -> those that changed.
    pub(super) fn restat(&mut self, root: &Path, now: HashMap<String, Stamp>) -> Vec<String> {
        let mut changed = vec![];
        for (f, s) in now {
            match self.stamps.get_mut(&f) {
                Some(old) if *old == s => {
                    // (some folders keep times to the second or two: a text
                    // written again just now, as long as before, looks the same)
                    if s.recent() {
                        if let Some(t) = self.texts.get_mut(&f) {
                            let now = fs::read(root.join(&f)).map(|b| String::from_utf8_lossy(&b).into_owned());
                            if now.as_deref().is_ok_and(|now| now != &**t) {
                                *t = Arc::from(now.unwrap());
                                changed.push(f);
                            }
                        }
                    }
                }
                Some(old) => {
                    *old = s;
                    self.texts.remove(&f);
                    changed.push(f);
                }
                None => { self.stamps.insert(f, s); }
            }
        }
        changed
    }
}

impl Board {
    /// What a text item says. (Looked at again: one changed outside the app
    /// is read again, and pages hear of it.)
    pub fn read_text(&self, item: &Item) -> Arc<str> {
        self.look(item, true).1.unwrap_or_else(|| Arc::from(""))
    }

    /// What a text item says, as it was when its file was last looked at
    /// (the folder is looked through about once a second, while a page is open).
    pub fn kept_text(&self, item: &Item) -> Arc<str> {
        self.look(item, false).1.unwrap_or_else(|| Arc::from(""))
    }

    /// What an item says if it's a text, or nothing.
    pub fn text_of(&self, item: &Item) -> Arc<str> {
        if item.kind == Kind::Text { self.read_text(item) } else { Arc::from("") }
    }

    /// An item's file's stamp: as last seen, or (`fresh`) as it is now.
    pub fn stamp(&self, item: &Item, fresh: bool) -> Option<Stamp> {
        self.look(item, fresh).0
    }

    fn look(&self, item: &Item, fresh: bool) -> (Option<Stamp>, Option<Arc<str>>) {
        self.files.lock().unwrap().look(&self.root, item, fresh)
    }

    /// The board wrote, moved or removed this file: what was known of it may be wrong.
    pub(super) fn forget(&mut self, rel: &str) {
        self.files.get_mut().unwrap().forget(rel);
    }
}
