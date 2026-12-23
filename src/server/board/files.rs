use super::{Board, Item, Map};
use std::{
    fs,
    path::Path,
    sync::Arc,
    time::UNIX_EPOCH,
};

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

    fn recent(&self) -> bool {
        let now = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        now.saturating_sub(self.mtime) < 3_000_000_000
    }

    pub fn version(&self) -> String {
        format!("{:x}{:x}", self.len, self.mtime % (1 << 48))
    }
}

/// What's known of the files, so that showing the board reads nothing from disk.
#[derive(Default)]
pub(super) struct Files {
    stamps: Map<String, Stamp>,
    texts: Map<String, Arc<str>>,
    /// Found changed on disk since `Board::take_changes`.
    pub(super) noticed: Vec<String>,
}

impl Files {
    /// `fresh`: as it is now, rather than as last seen.
    fn look(&mut self, root: &Path, item: &Item, fresh: bool) -> (Option<Stamp>, Option<Arc<str>>) {
        let Files { stamps, texts, noticed } = self;
        let is_text = item.kind.is_words();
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
        // Stamped before it's read: if it changes meanwhile, it's read again later.
        let Ok(bytes) = fs::read(&path) else { return (None, None) };
        let text: Arc<str> = Arc::from(String::from_utf8_lossy(&bytes));
        texts.insert(item.file.clone(), text.clone());
        (Some(stamp), Some(text))
    }

    pub(super) fn forget(&mut self, rel: &str) {
        self.stamps.remove(rel);
        self.texts.remove(rel);
    }

    pub(super) fn restat(&mut self, root: &Path, now: Map<String, Stamp>) -> Vec<String> {
        let mut changed = vec![];
        for (f, s) in now {
            match self.stamps.get_mut(&f) {
                Some(old) if *old == s => {
                    // Some disks keep times to 2 s only: a text written again just now, as long as before, looks the same.
                    if s.recent()
                        && let Some(t) = self.texts.get_mut(&f) {
                            let now = fs::read(root.join(&f)).map(|b| String::from_utf8_lossy(&b).into_owned());
                            if now.as_deref().is_ok_and(|now| now != &**t) {
                                *t = Arc::from(now.unwrap());
                                changed.push(f);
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
    pub fn read_text(&self, item: &Item) -> Arc<str> {
        self.look(item, true).1.unwrap_or_else(|| Arc::from(""))
    }

    pub fn kept_text(&self, item: &Item) -> Arc<str> {
        self.look(item, false).1.unwrap_or_else(|| Arc::from(""))
    }

    pub fn text_of(&self, item: &Item) -> Arc<str> {
        if item.kind.is_words() { self.read_text(item) } else { Arc::from("") }
    }

    /// Of an item, as last seen.
    pub fn middle(&self, item: &Item) -> (f64, f64) {
        if item.kind.is_words() { item.middle(&self.kept_text(item)) } else { item.middle("") }
    }

    pub fn stamp(&self, item: &Item, fresh: bool) -> Option<Stamp> {
        self.look(item, fresh).0
    }

    fn look(&self, item: &Item, fresh: bool) -> (Option<Stamp>, Option<Arc<str>>) {
        self.files.lock().unwrap().look(&self.root, item, fresh)
    }

    /// To be called when the board writes, moves or removes this file.
    pub(super) fn forget(&mut self, rel: &str) {
        self.files.get_mut().unwrap().forget(rel);
    }
}
