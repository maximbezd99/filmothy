//! A board is a folder on disk:
//!
//!   <folder>/moodboard.json   index of every item (position, size, caption...)
//!   <folder>/images/          image files
//!   <folder>/videos/          video files
//!   <folder>/texts/           text references, one .md file each
//!   <folder>/audio/           sounds: music, voices
//!   <folder>/timelines/       video edits, one .json file each (see `timeline`)
//!   <folder>/.posters/        a still from a video the server can't read (made by the browser)
//!   <folder>/.frames/         keyframes of each video
//!   <folder>/.trash/          files of deleted items (recoverable by hand)
//!   <folder>/.renders/        timelines being rendered, and parts rendered to look at
//!
//! `Board` keeps its index to itself: it's read through its methods, and
//! changed only through them, each of which marks what it changed (see
//! `changes`). Nothing here knows about the app around it.

mod changes;
mod files;
mod generation;
mod items;
mod layout;
mod map;
mod model;
mod names;
mod pages;
pub mod peek;
mod scan;
mod tags;
pub mod timeline;
mod zones;

pub use changes::Changes;
pub use map::Map;
pub use files::Stamp;
pub use generation::{GenRef, Generation, GenerationStatus, Job, Media, RefRole};
pub use model::*;
pub use names::{display_path, frames_folder, resolve_in, sanitize};
pub use scan::Listing;
pub use tags::tag_name;

use crate::error::{Error, Result};
use files::Files;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub const INDEX_FILE: &str = "moodboard.json";
pub const IMAGES_DIR: &str = "images";
pub const VIDEOS_DIR: &str = "videos";
pub const TEXTS_DIR: &str = "texts";
pub const AUDIO_DIR: &str = "audio";
pub const TIMELINES_DIR: &str = "timelines";
pub const POSTERS_DIR: &str = ".posters";
pub const FRAMES_DIR: &str = ".frames";
pub const TRASH_DIR: &str = ".trash";
/// Timelines rendered to video, before they go on the board (and parts kept just to look at).
pub const RENDERS_DIR: &str = ".renders";

pub struct Board {
    root: PathBuf,
    index: Index,
    /// What's known of its files (see `Files`).
    files: Mutex<Files>,
    /// What changed since `take_changes` was last called.
    changes: Changes,
    /// Where each item is in `index.items`, by id…
    at: Map<String, usize>,
    /// …and the ids of the items showing each file.
    by_file: Map<String, Vec<String>>,
    /// The last id given out (time in ns, and a count within it).
    last_id: (u64, u64),
}

impl Board {
    pub fn is_board(dir: &Path) -> bool {
        dir.join(INDEX_FILE).is_file()
    }

    /// Open a folder as a board, creating the index and subfolders if needed.
    pub fn open(dir: &Path) -> Result<Board> {
        if !dir.is_dir() {
            return Err(Error::not_found("folder does not exist"));
        }
        let root = dir.canonicalize()?;
        for d in [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR, AUDIO_DIR, TIMELINES_DIR] {
            fs::create_dir_all(root.join(d))?;
        }
        let index_path = root.join(INDEX_FILE);
        let is_new = !index_path.exists();
        let index = if is_new {
            Index { version: 1, items: vec![], tags: vec![], zones: vec![], generations: vec![], pages: vec![], frames_version: crate::media::keyframes::VERSION }
        } else {
            serde_json::from_str(&fs::read_to_string(&index_path)?)
                .map_err(|e| Error::new(crate::error::Kind::Unreadable, format!("{INDEX_FILE} is not valid: {e}")))?
        };
        let mut board = Board { root, index, files: Default::default(), changes: Changes::default(), at: Map::default(), by_file: Map::default(), last_id: (0, 0) };
        board.reindex();
        let paged = board.fix_pages();
        let found = board.rescan()?;
        let filled = board.fill_image_sizes();
        let redo = board.redo_old_frames();
        if (is_new && !found) || filled || paged || redo || board.changes.index {
            board.save()?;
        }
        // (whoever opens it shows all of it)
        board.changes = Changes::default();
        Ok(board)
    }

    /// Write the index file.
    pub fn save(&mut self) -> Result<()> {
        let tmp = self.root.join(".moodboard.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&self.index)?)?;
        fs::rename(&tmp, self.root.join(INDEX_FILE))?;
        Ok(())
    }

    /// What changed since this was last asked, including files found changed
    /// on disk meanwhile; from now on, nothing has.
    pub fn take_changes(&mut self) -> Changes {
        let noticed = std::mem::take(&mut self.files.get_mut().unwrap().noticed);
        for f in noticed {
            self.changed_file(&f);
        }
        std::mem::take(&mut self.changes)
    }

    // ---------- reading ----------

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| display_path(&self.root))
    }

    /// Every item, in the order they're kept.
    pub fn items(&self) -> &[Item] {
        &self.index.items
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.at.get(id).map(|&n| &self.index.items[n])
    }

    /// Where an item is among `items`.
    pub fn position(&self, id: &str) -> Option<usize> {
        self.at.get(id).copied()
    }

    /// The items showing a file: the same thing, on one page or several.
    pub fn places<'a>(&'a self, file: &str) -> impl Iterator<Item = &'a Item> + 'a {
        self.by_file.get(file).into_iter().flatten().filter_map(|id| self.item(id))
    }

    /// The same thing's other places on the board.
    pub fn others<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = &'a Item> + 'a {
        self.places(&item.file).filter(move |i| i.id != item.id)
    }

    /// For a reference: the item it's a reference to, wherever that is now.
    /// The original is simply the one that was there first (ids grow with
    /// time), so if it's deleted, the oldest reference takes over.
    pub fn original<'a>(&'a self, item: &'a Item) -> Option<&'a Item> {
        let id = oldest_id(&item.id, self.others(item).map(|i| i.id.as_str()))?;
        self.item(id)
    }

    pub fn tags(&self) -> &[Tag] {
        &self.index.tags
    }

    pub fn zones(&self) -> &[Zone] {
        &self.index.zones
    }

    pub fn pages(&self) -> &[Page] {
        &self.index.pages
    }

    /// Resolve a relative path to a file inside the board, refusing anything
    /// that escapes the board folder.
    pub fn resolve(&self, rel: &str) -> Option<PathBuf> {
        resolve_in(&self.root, rel)
    }

    /// A new id: later than any given before (ids are compared by age).
    pub fn new_id(&mut self) -> String {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        self.last_id = if nanos > self.last_id.0 { (nanos, 0) } else { (self.last_id.0, self.last_id.1 + 1) };
        format!("{:x}{:04x}", self.last_id.0, self.last_id.1 & 0xffff)
    }

    // ---------- changing (only here, in board/) ----------

    fn item_mut(&mut self, id: &str) -> Option<&mut Item> {
        self.at.get(id).map(|&n| &mut self.index.items[n])
    }

    /// An item changed: it, and its other places (they show it too).
    fn changed(&mut self, id: &str) {
        self.changes.index = true;
        match self.item(id).map(|i| i.file.clone()) {
            Some(file) => self.changed_file(&file),
            None => self.changes.item(id),
        }
    }

    /// The items showing a file need showing again (the index itself may not have changed).
    fn changed_file(&mut self, file: &str) {
        for id in self.by_file.get(file).into_iter().flatten() {
            self.changes.item(id);
        }
    }

    /// Something other than items changed: tags, zones, pages, generations.
    fn changed_board(&mut self) {
        self.changes.board = true;
        self.changes.index = true;
    }

    /// Add an item at the end.
    fn push(&mut self, item: Item) {
        self.at.insert(item.id.clone(), self.index.items.len());
        self.by_file.entry(item.file.clone()).or_default().push(item.id.clone());
        let id = item.id.clone();
        self.index.items.push(item);
        self.changed(&id);
    }

    /// Remove the items `gone` says, and return them.
    fn remove_where(&mut self, gone: impl Fn(&Item) -> bool) -> Vec<Item> {
        // (mostly nothing is: then the items stay where they are)
        if !self.index.items.iter().any(&gone) {
            return vec![];
        }
        let (out, keep): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.index.items).into_iter().partition(|i| gone(i));
        self.index.items = keep;
        if out.is_empty() {
            return out;
        }
        self.reindex();
        for i in &out {
            self.changes.index = true;
            self.changes.remove(&i.id);
            // (their other places now have one place fewer)
            self.changed_file(&i.file);
        }
        out
    }

    /// Find every item again (after items were removed).
    fn reindex(&mut self) {
        self.at.clear();
        self.by_file.clear();
        for (n, i) in self.index.items.iter().enumerate() {
            self.at.insert(i.id.clone(), n);
            self.by_file.entry(i.file.clone()).or_default().push(i.id.clone());
        }
    }

    /// Keyframes chosen in an older way are taken again (in the background;
    /// the posters stay until then). Videos that couldn't be read stay so.
    fn redo_old_frames(&mut self) -> bool {
        if self.index.frames_version >= crate::media::keyframes::VERSION {
            return false;
        }
        for item in &mut self.index.items {
            if item.frames.as_ref().is_some_and(|f| !f.is_empty()) {
                item.frames = None;
            }
        }
        self.index.frames_version = crate::media::keyframes::VERSION;
        true
    }
}

/// The time, in Unix seconds.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
