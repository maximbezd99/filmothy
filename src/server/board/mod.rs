//! A board is a folder on disk with an index file. `Board` is changed only through its methods, each
//! of which marks what it changed (`Changes`).

mod changes;
pub mod character;
pub mod edit;
mod files;
mod generation;
pub mod id;
mod items;
mod layout;
mod map;
mod model;
mod names;
mod numbers;
mod pages;
mod past;
pub mod peek;
mod pattern;
mod pick;
mod scan;
mod sections;
mod tags;
mod told;
pub mod timeline;
mod trash;
mod words;
mod zones;

pub use items::{MEDIA_HEAD, media_kind};
pub use changes::{Changes, Labels, State};
pub use map::Map;
pub use files::Stamp;
pub use generation::{GenRef, Generation, GenerationStatus, Job, Media, RefRole};
pub use model::{
    AUDIO_EXTS, AUDIO_HEIGHT, CHARACTER_SHAPE, DEFAULT_PAGE_ID, Deleted, IMAGE_EXTS, Index, Item, ItemPatch, Keyframe, Kind, Page, Place, Priority,
    TEXT_EXTS, TIMELINE_EXTS, TIMELINE_PANEL, Tag, TagColor, VIDEO_EXTS, Zone, ZonePatch, default_page_id, oldest_id, text_height,
};
pub use past::{Changed, Past, Undone};
pub use pages::page_names;
pub use pick::{Pick, Picked, Which, area, pick, pick_deleted};
pub use names::{frames_folder, move_to, plain, real_folder, real_path, resolve_in, sanitize};
pub use scan::Listing;
pub use sections::{Section, reading_order};
pub use tags::tag_name;
pub use trash::{Gone, KEPT_FOR, TRASH_DIR, Trash};
pub use numbers::ItemKey;
pub use pattern::Pattern;
pub use words::{Words, age, few, nearest};

use crate::error::{Error, Result};
use files::Files;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub const INDEX_FILE: &str = "filmothy.json";
pub const IMAGES_DIR: &str = "images";
pub const VIDEOS_DIR: &str = "videos";
pub const TEXTS_DIR: &str = "texts";
pub const AUDIO_DIR: &str = "audio";
pub const TIMELINES_DIR: &str = "timelines";
pub const CHARACTERS_DIR: &str = "characters";
pub const POSTERS_DIR: &str = ".posters";
pub const FRAMES_DIR: &str = ".frames";
pub const RENDERS_DIR: &str = ".renders";
/// Files on their way to the board.
pub const INCOMING_DIR: &str = ".incoming";

pub struct Board {
    id: String,
    root: PathBuf,
    index: Index,
    files: Mutex<Files>,
    trash: Trash<Item>,
    changes: Changes,
    /// Index into `index.items`, by id.
    by_id: Map<String, usize>,
    by_file: Map<String, Vec<String>>,
    by_n: Map<u32, String>,
    /// The tags, zones and pages as they were at `take_changes`.
    labels: Labels,
    /// Nanoseconds, and a count within them.
    last_id: (u64, u64),
}

impl Board {
    pub fn is_board(dir: &Path) -> bool {
        dir.join(INDEX_FILE).is_file()
    }

    pub fn open(dir: &Path) -> Result<Board> {
        if !dir.is_dir() {
            return Err(Error::not_found("folder does not exist"));
        }
        let root = real_folder(dir)?;
        for d in [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR, AUDIO_DIR, TIMELINES_DIR, CHARACTERS_DIR] {
            fs::create_dir_all(root.join(d))?;
        }
        let (id, index_path) = (id::of(&root)?, root.join(INDEX_FILE));
        let is_new = !index_path.exists();
        let index = if is_new {
            Index {
                version: 1, items: vec![], tags: vec![], zones: vec![], styles: vec![], generations: vec![], pages: vec![],
                frames_version: crate::media::keyframes::VERSION, last_n: 0,
            }
        } else {
            serde_json::from_str(&fs::read_to_string(&index_path)?)
                .map_err(|e| Error::new(crate::error::ErrorKind::Unreadable, format!("{INDEX_FILE} is not valid: {e}")))?
        };
        let mut board = Board {
            id, trash: Trash::of(&root), root, index, files: Default::default(), changes: Changes::default(),
            by_id: Map::default(), by_file: Map::default(), by_n: Map::default(), labels: Labels::default(), last_id: (0, 0),
        };
        let numbered = board.number_items();
        board.reindex();
        let paged = board.fix_pages();
        let found = board.rescan()?;
        let filled = board.fill_image_sizes();
        let redo = board.redo_old_frames();
        // Something that can't be erased is no reason not to open it.
        if let Err(e) = board.tidy_trash(now()) {
            eprintln!("The trash of {}: {e}", board.name());
        }
        if (is_new && !found) || filled || paged || numbered || redo || board.changes.index {
            board.save()?;
        }
        // Whoever opens it shows all of it.
        board.changes = Changes::default();
        board.labels = board.labels();
        Ok(board)
    }

    pub fn save(&mut self) -> Result<()> {
        self.trash.save()?;
        let tmp = self.root.join(".filmothy.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&self.index)?)?;
        fs::rename(&tmp, self.root.join(INDEX_FILE))?;
        Ok(())
    }

    pub fn take_changes(&mut self) -> Changes {
        let noticed = std::mem::take(&mut self.files.get_mut().unwrap().noticed);
        for f in noticed {
            self.changed_file(&f);
            self.changes.outside.push(f);
        }
        if self.changes.board {
            let now = self.labels();
            let was = std::mem::replace(&mut self.labels, now);
            self.changes.labels = (was != self.labels).then_some(was);
        }
        std::mem::take(&mut self.changes)
    }

    fn labels(&self) -> Labels {
        Labels { tags: self.index.tags.clone(), zones: self.index.zones.clone(), pages: self.index.pages.clone() }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn name(&self) -> String {
        self.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.root.display().to_string())
    }

    pub fn items(&self) -> &[Item] {
        &self.index.items
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.by_id.get(id).map(|&n| &self.index.items[n])
    }

    pub fn position(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    pub fn places<'a>(&'a self, file: &str) -> impl Iterator<Item = &'a Item> + 'a {
        self.by_file.get(file).into_iter().flatten().filter_map(|id| self.item(id))
    }

    pub fn others<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = &'a Item> + 'a {
        self.places(&item.file).filter(move |i| i.id != item.id)
    }

    /// The oldest item showing the same file, if this isn't it: should that go, the next oldest takes over.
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

    pub fn resolve(&self, rel: &str) -> Option<PathBuf> {
        resolve_in(&self.root, rel)
    }

    /// Always later than any before: ids are compared by age.
    pub fn new_id(&mut self) -> String {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        self.last_id = if nanos > self.last_id.0 { (nanos, 0) } else { (self.last_id.0, self.last_id.1 + 1) };
        format!("{:x}{:04x}", self.last_id.0, self.last_id.1 & 0xffff)
    }

    /// Whether it looks like one of `new_id`, not like a name.
    pub fn is_id(key: &str) -> bool {
        key.len() >= 16 && key.bytes().all(|c| c.is_ascii_hexdigit())
    }

    fn item_mut(&mut self, id: &str) -> Option<&mut Item> {
        let item = self.by_id.get(id).map(|&n| &mut self.index.items[n])?;
        self.changes.before(item);
        Some(item)
    }

    fn changed(&mut self, id: &str) {
        self.changes.index = true;
        match self.item(id).map(|i| i.file.clone()) {
            Some(file) => self.changed_file(&file),
            None => self.changes.item(id),
        }
    }

    fn changed_file(&mut self, file: &str) {
        for id in self.by_file.get(file).into_iter().flatten() {
            self.changes.item(id);
        }
    }

    fn changed_board(&mut self) {
        self.changes.board = true;
        self.changes.index = true;
    }

    fn new_item(&mut self, kind: Kind, file: String, (x, y): (f64, f64), w: f64, page: String) -> Item {
        let (id, n, z) = (self.new_id(), self.next_n(), self.next_z());
        Item {
            id, n, kind, file, x, y, w, z, font: None, caption: String::new(), source: None, added: now(),
            iw: None, ih: None, seconds: None, poster: None, frames: None, wave: None, priority: Priority::Default, tags: vec![],
            generation: None, page,
        }
    }

    fn push(&mut self, item: Item) {
        self.by_id.insert(item.id.clone(), self.index.items.len());
        self.by_file.entry(item.file.clone()).or_default().push(item.id.clone());
        self.by_n.insert(item.n, item.id.clone());
        let id = item.id.clone();
        self.changes.added(&id);
        self.index.items.push(item);
        self.changed(&id);
    }

    fn remove_where(&mut self, gone: impl Fn(&Item) -> bool) -> Vec<Item> {
        if !self.index.items.iter().any(&gone) {
            return vec![];
        }
        let (out, keep): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.index.items).into_iter().partition(|i| gone(i));
        self.index.items = keep;
        self.reindex();
        for i in &out {
            self.changes.index = true;
            self.changes.before(i);
            self.changes.remove(&i.id);
            // Its other places have one fewer now.
            self.changed_file(&i.file);
        }
        out
    }

    fn reindex(&mut self) {
        self.by_id.clear();
        self.by_file.clear();
        self.by_n.clear();
        for (n, i) in self.index.items.iter().enumerate() {
            self.by_id.insert(i.id.clone(), n);
            self.by_n.insert(i.n, i.id.clone());
            self.by_file.entry(i.file.clone()).or_default().push(i.id.clone());
        }
    }

    fn redo_old_frames(&mut self) -> bool {
        if self.index.frames_version >= crate::media::keyframes::VERSION {
            return false;
        }
        for item in &mut self.index.items {
            // An empty list stays: that video can't be read.
            if item.frames.as_ref().is_some_and(|f| !f.is_empty()) {
                item.frames = None;
            }
        }
        self.index.frames_version = crate::media::keyframes::VERSION;
        true
    }
}

/// Unix seconds.
pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
