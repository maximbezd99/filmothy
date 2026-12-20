//! A board is a folder on disk:
//!
//!   <folder>/moodboard.json   index of every item (position, size, caption...)
//!   <folder>/images/          image files
//!   <folder>/texts/           text references, one .md file each
//!   <folder>/.trash/          files of deleted items (recoverable by hand)

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub const INDEX_FILE: &str = "moodboard.json";
pub const IMAGES_DIR: &str = "images";
pub const TEXTS_DIR: &str = "texts";
pub const TRASH_DIR: &str = ".trash";

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"];
const TEXT_EXTS: &[&str] = &["md", "txt"];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Text,
}

/// Something on the board: an image or a piece of text.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    /// Path relative to the board folder, always with `/` separators.
    pub file: String,
    /// Left edge, in canvas px.
    pub x: f64,
    /// Top edge, in canvas px.
    pub y: f64,
    /// Width, in canvas px.
    pub w: f64,
    /// Stacking order; higher is drawn on top.
    #[serde(default)]
    pub z: i64,
    /// Font size for text items, in px (default 28).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<f64>,
    /// Caption shown under an image.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
    /// Where the item came from (URL), if it was downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// When it was added (Unix seconds).
    #[serde(default)]
    pub added: u64,
    /// Natural pixel size of an image (unknown for some formats, e.g. SVG).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iw: Option<u32>,
    /// Natural pixel height of an image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ih: Option<u32>,
    /// How much the item matters: `prioritized` items are the key
    /// references, `disabled` ones should be ignored.
    #[serde(default, skip_serializing_if = "Priority::is_default")]
    pub priority: Priority,
    /// Ids of the board's tags on this item (see the board's `tags`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// For generated images: how the image was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<Generation>,
    /// Id of the page the item is on (see the board's `pages`).
    #[serde(default = "default_page_id")]
    pub page: String,
}

pub const DEFAULT_PAGE_ID: &str = "default";
fn default_page_id() -> String {
    DEFAULT_PAGE_ID.to_string()
}

/// A page of a board. Every board has at least one; new boards start with "Default".
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Page {
    pub id: String,
    pub name: String,
}

impl Page {
    fn default_page() -> Page {
        Page { id: DEFAULT_PAGE_ID.into(), name: "Default".into() }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Disabled,
    #[default]
    Default,
    Prioritized,
}

impl Priority {
    fn is_default(&self) -> bool {
        *self == Priority::Default
    }
}

/// The colours a tag can have.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TagColor {
    Gray,
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Pink,
}

impl TagColor {
    pub const ALL: [TagColor; 8] = [
        TagColor::Gray, TagColor::Red, TagColor::Orange, TagColor::Yellow,
        TagColor::Green, TagColor::Blue, TagColor::Purple, TagColor::Pink,
    ];
}

/// A tag defined on a board.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: TagColor,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum GenerationStatus {
    Ok,
    Failed,
}

/// A reference image given to a generation.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct GenRef {
    /// The copy that was sent, relative to the board folder (e.g. `.refs/1a2b….jpg`).
    pub file: String,
    /// The board item it came from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The link it was downloaded from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// One image generation: kept in the board's generation log, and on the
/// image it produced.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Generation {
    pub id: String,
    pub status: GenerationStatus,
    pub prompt: String,
    /// OpenRouter model id.
    pub model: String,
    /// The model's display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// When it was started (Unix seconds).
    pub started: u64,
    /// How long it took, in milliseconds.
    pub duration_ms: u64,
    /// What OpenRouter charged, in US dollars (when reported).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// The provider that ran the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// OpenRouter's id for the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_id: Option<String>,
    /// Pixel size of the image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The image item it produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Reference images the model was given, in order. Each is a copy kept in
    /// the board's `.refs` folder, so the record stays whole even if the
    /// original is deleted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<GenRef>,
}

impl Item {
    /// Displayed height, when it can be known without rendering (images only).
    pub fn height(&self) -> Option<f64> {
        match (self.kind, self.iw, self.ih) {
            (Kind::Image, Some(iw), Some(ih)) if iw > 0 => Some(self.w * ih as f64 / iw as f64),
            _ => None,
        }
    }
}

/// Changes every time any board is modified, opened or closed, so clients can
/// cheaply tell whether they need to reload.
static REV: AtomicU64 = AtomicU64::new(1);

pub fn rev() -> u64 {
    REV.load(Ordering::Relaxed)
}

/// Wakes everyone waiting for a change (see `changed`).
static CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub fn bump_rev() {
    REV.fetch_add(1, Ordering::Relaxed);
    CHANGED.notify_waiters();
}

/// Wait until the revision changes, or until `max` has passed.
pub async fn changed(since: u64, max: std::time::Duration) {
    let wait = CHANGED.notified();
    if rev() != since {
        return;
    }
    let _ = tokio::time::timeout(max, wait).await;
}

#[derive(Serialize, Deserialize)]
pub struct Index {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub items: Vec<Item>,
    /// Tags defined on this board.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
    /// Every image generation on this board, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generations: Vec<Generation>,
    /// The board's pages, in order. Never empty.
    #[serde(default)]
    pub pages: Vec<Page>,
}

fn one() -> u32 {
    1
}

/// Changes to an item. Only the fields given are changed.
#[derive(Deserialize, Default, ToSchema)]
pub struct ItemPatch {
    /// Left edge, in canvas px.
    pub x: Option<f64>,
    /// Top edge, in canvas px.
    pub y: Option<f64>,
    /// Width, in canvas px.
    pub w: Option<f64>,
    /// Stacking order; higher is drawn on top.
    pub z: Option<i64>,
    /// Font size in px (text items). 0 resets to the default.
    pub font: Option<f64>,
    /// Caption (image items). Empty string removes it.
    pub caption: Option<String>,
    /// New text (text items).
    pub text: Option<String>,
    pub priority: Option<Priority>,
    /// Tag ids, replacing the item's tags. Unknown ids are ignored.
    pub tags: Option<Vec<String>>,
    /// Move the item to this page (id or name).
    pub page: Option<String>,
}

/// An item that was removed, and where its file went.
pub struct Deleted {
    pub item: Item,
    /// The file's new place in `.trash/`, relative to the board folder.
    pub trashed: Option<String>,
}

pub struct Board {
    pub root: PathBuf,
    pub index: Index,
}

/// Placement and options for a new item. Leave out x/y to place it to the
/// right of existing content.
#[derive(Deserialize, Default, Clone, ToSchema)]
pub struct Place {
    /// Left edge, in canvas px.
    pub x: Option<f64>,
    /// Top edge, in canvas px.
    pub y: Option<f64>,
    /// Width, in canvas px (default 300 for images, 320 for text).
    pub w: Option<f64>,
    /// Font size in px (text only, default 28).
    pub font: Option<f64>,
    /// Caption (images only).
    pub caption: Option<String>,
    /// Page to add it to (id or name). Default: the first page.
    pub page: Option<String>,
}

impl Board {
    pub fn is_board(dir: &Path) -> bool {
        dir.join(INDEX_FILE).is_file()
    }

    /// Open a folder as a board, creating the index and subfolders if needed.
    pub fn open(dir: &Path) -> io::Result<Board> {
        if !dir.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "folder does not exist"));
        }
        let root = dir.canonicalize()?;
        fs::create_dir_all(root.join(IMAGES_DIR))?;
        fs::create_dir_all(root.join(TEXTS_DIR))?;
        let index_path = root.join(INDEX_FILE);
        let is_new = !index_path.exists();
        let index = if is_new {
            Index { version: 1, items: vec![], tags: vec![], generations: vec![], pages: vec![] }
        } else {
            serde_json::from_str(&fs::read_to_string(&index_path)?).map_err(|e| {
                io::Error::new(io::ErrorKind::InvalidData, format!("{INDEX_FILE} is not valid: {e}"))
            })?
        };
        let mut board = Board { root, index };
        let paged = board.fix_pages();
        let changed = board.rescan()?;
        let filled = board.fill_image_sizes();
        if (is_new && !changed) || filled || paged {
            board.save()?;
        }
        Ok(board)
    }

    /// Make sure there's at least one page and every item is on a page that exists.
    fn fix_pages(&mut self) -> bool {
        let mut changed = false;
        if self.index.pages.is_empty() {
            self.index.pages.push(Page::default_page());
            changed = true;
        }
        let first = self.index.pages[0].id.clone();
        let ids: HashSet<String> = self.index.pages.iter().map(|p| p.id.clone()).collect();
        for item in &mut self.index.items {
            if !ids.contains(&item.page) {
                item.page = first.clone();
                changed = true;
            }
        }
        changed
    }

    /// Find a page by id or (case-insensitive) name.
    pub fn find_page(&self, key: &str) -> Option<&Page> {
        let key = key.trim();
        self.index.pages.iter().find(|p| p.id == key).or_else(|| self.index.pages.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
    }

    /// The page id for a new item: the one asked for, or the first page.
    fn page_for(&self, key: Option<&str>) -> io::Result<String> {
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => self.find_page(k).map(|p| p.id.clone()).ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, format!("there's no page called \"{k}\""))
            }),
            None => Ok(self.index.pages[0].id.clone()),
        }
    }

    /// Record pixel sizes for images indexed before sizes were tracked.
    fn fill_image_sizes(&mut self) -> bool {
        let mut any = false;
        for item in self.index.items.iter_mut().filter(|i| i.kind == Kind::Image && i.iw.is_none()) {
            if let Ok(s) = imagesize::size(self.root.join(&item.file)) {
                item.iw = Some(s.width as u32);
                item.ih = Some(s.height as u32);
                any = true;
            }
        }
        any
    }

    pub fn name(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| display_path(&self.root))
    }

    pub fn save(&self) -> io::Result<()> {
        let tmp = self.root.join(".moodboard.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&self.index)?)?;
        fs::rename(&tmp, self.root.join(INDEX_FILE))?;
        bump_rev();
        Ok(())
    }

    /// Resolve a relative path to a file inside the board, refusing anything
    /// that escapes the board folder.
    pub fn resolve(&self, rel: &str) -> Option<PathBuf> {
        let p = self.root.join(rel).canonicalize().ok()?;
        (p.starts_with(&self.root) && p.is_file()).then_some(p)
    }

    pub fn read_text(&self, item: &Item) -> String {
        fs::read(self.root.join(&item.file))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default()
    }

    pub fn next_z(&self) -> i64 {
        self.index.items.iter().map(|i| i.z).max().unwrap_or(0) + 1
    }

    /// Sync the index with what's actually on disk:
    /// - images dropped straight into the board folder are moved into images/
    /// - files in images/ and texts/ that aren't indexed yet are added
    /// - items whose file was removed are dropped
    ///
    /// Returns whether anything changed (and saves if so).
    pub fn rescan(&mut self) -> io::Result<bool> {
        let mut changed = false;

        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            if !path.is_file() || hidden(&path) || !has_ext(&path, IMAGE_EXTS) {
                continue;
            }
            let stem = sanitize(&path.file_stem().unwrap_or_default().to_string_lossy(), "image");
            let ext = ext_of(&path).unwrap_or_default();
            let dest = unique_path(&self.root.join(IMAGES_DIR), &stem, &ext);
            fs::rename(&path, dest)?;
        }

        let root = self.root.clone();
        let before = self.index.items.len();
        self.index.items.retain(|i| root.join(&i.file).is_file());
        changed |= self.index.items.len() != before;

        let known: HashSet<String> = self.index.items.iter().map(|i| i.file.clone()).collect();
        let mut found = vec![];
        for (dir, kind, exts) in [(IMAGES_DIR, Kind::Image, IMAGE_EXTS), (TEXTS_DIR, Kind::Text, TEXT_EXTS)] {
            let Ok(entries) = fs::read_dir(root.join(dir)) else { continue };
            let mut names: Vec<String> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && !hidden(p) && has_ext(p, exts))
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect();
            names.sort();
            for name in names {
                let rel = format!("{dir}/{name}");
                if !known.contains(&rel) {
                    found.push((kind, rel));
                }
            }
        }

        if !found.is_empty() {
            // Lay new items out in a grid to the right of existing content.
            let start_x = self
                .index
                .items
                .iter()
                .map(|i| i.x + i.w)
                .fold(f64::NEG_INFINITY, f64::max);
            let start_x = if start_x.is_finite() { start_x + 80.0 } else { 0.0 };
            let start_y = self.index.items.iter().map(|i| i.y).fold(f64::INFINITY, f64::min);
            let start_y = if start_y.is_finite() { start_y } else { 0.0 };
            let mut z = self.next_z();
            for (n, (kind, rel)) in found.into_iter().enumerate() {
                let size = (kind == Kind::Image).then(|| imagesize::size(root.join(&rel)).ok()).flatten();
                self.index.items.push(Item {
                    id: new_id(),
                    kind,
                    file: rel,
                    x: start_x + (n % 4) as f64 * 340.0,
                    y: start_y + (n / 4) as f64 * 340.0,
                    w: if kind == Kind::Image { 300.0 } else { 260.0 },
                    z,
                    font: None,
                    caption: String::new(),
                    source: None,
                    added: now(),
                    iw: size.as_ref().map(|s| s.width as u32),
                    ih: size.as_ref().map(|s| s.height as u32),
                    priority: Priority::Default,
                    tags: vec![],
                    generation: None,
                    page: self.index.pages.first().map(|p| p.id.clone()).unwrap_or_else(default_page_id),
                });
                z += 1;
            }
            changed = true;
        }

        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    pub fn add_image(&mut self, bytes: &[u8], name_hint: &str, place: Place, source: Option<String>) -> io::Result<Item> {
        let ext = sniff_image(bytes).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "that file is not a supported image")
        })?;
        let stem = Path::new(name_hint)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let page = self.page_for(place.page.as_deref())?;
        let dest = unique_path(&self.root.join(IMAGES_DIR), &sanitize(&stem, "image"), ext);
        fs::write(&dest, bytes)?;
        let size = imagesize::blob_size(bytes).ok();
        let w = place.w.unwrap_or(300.0).max(20.0);
        let (x, y) = self.place(&place, w, &page);
        let item = Item {
            id: new_id(),
            kind: Kind::Image,
            file: format!("{IMAGES_DIR}/{}", dest.file_name().unwrap().to_string_lossy()),
            x,
            y,
            w,
            z: self.next_z(),
            font: None,
            caption: place.caption.unwrap_or_default().trim().to_string(),
            source,
            added: now(),
            iw: size.as_ref().map(|s| s.width as u32),
            ih: size.as_ref().map(|s| s.height as u32),
            priority: Priority::Default,
            tags: vec![],
            generation: None,
            page,
        };
        self.index.items.push(item.clone());
        self.save()?;
        Ok(item)
    }

    pub fn add_text(&mut self, text: &str, place: Place) -> io::Result<Item> {
        let page = self.page_for(place.page.as_deref())?;
        let words: Vec<&str> = text.split_whitespace().take(6).collect();
        let stem = sanitize(&words.join("-").to_lowercase(), "note");
        let dest = unique_path(&self.root.join(TEXTS_DIR), &stem, "md");
        fs::write(&dest, text)?;
        let w = place.w.unwrap_or(320.0).max(20.0);
        let (x, y) = self.place(&place, w, &page);
        let item = Item {
            id: new_id(),
            kind: Kind::Text,
            file: format!("{TEXTS_DIR}/{}", dest.file_name().unwrap().to_string_lossy()),
            x,
            y,
            w,
            z: self.next_z(),
            font: place.font.filter(|f| *f > 0.0).map(|f| f.clamp(6.0, 400.0)),
            caption: String::new(),
            source: None,
            added: now(),
            iw: None,
            ih: None,
            priority: Priority::Default,
            tags: vec![],
            generation: None,
            page,
        };
        self.index.items.push(item.clone());
        self.save()?;
        Ok(item)
    }

    /// Where to put a new item: the requested position, or else just to the
    /// right of everything already on the board.
    fn place(&self, place: &Place, _w: f64, page: &str) -> (f64, f64) {
        if let (Some(x), Some(y)) = (place.x, place.y) {
            return (x, y);
        }
        let items: Vec<&Item> = self.index.items.iter().filter(|i| i.page == page).collect();
        if items.is_empty() {
            return (place.x.unwrap_or(0.0), place.y.unwrap_or(0.0));
        }
        let right = items.iter().map(|i| i.x + i.w).fold(f64::NEG_INFINITY, f64::max);
        let top = items.iter().map(|i| i.y).fold(f64::INFINITY, f64::min);
        (place.x.unwrap_or(right + 60.0), place.y.unwrap_or(top))
    }

    pub fn update(&mut self, id: &str, patch: ItemPatch) -> io::Result<Option<Item>> {
        let root = self.root.clone();
        let Some(item) = self.index.items.iter_mut().find(|i| i.id == id) else {
            return Ok(None);
        };
        if let Some(v) = patch.x { item.x = v; }
        if let Some(v) = patch.y { item.y = v; }
        if let Some(v) = patch.w { item.w = v.max(20.0); }
        if let Some(v) = patch.z { item.z = v; }
        if let Some(v) = patch.font { item.font = (v > 0.0).then_some(v.clamp(6.0, 400.0)); }
        if let Some(v) = patch.caption { item.caption = v.trim().to_string(); }
        if let Some(text) = patch.text {
            if item.kind == Kind::Text {
                fs::write(root.join(&item.file), text)?;
            }
        }
        if let Some(p) = patch.priority { item.priority = p; }
        if let Some(key) = patch.page.as_deref() {
            let key = key.trim();
            let id = self.index.pages.iter().find(|p| p.id == key)
                .or_else(|| self.index.pages.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
                .map(|p| p.id.clone())
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, format!("there's no page called \"{key}\"")))?;
            item.page = id;
        }
        if let Some(tags) = patch.tags {
            let mut seen = HashSet::new();
            item.tags = tags
                .into_iter()
                .filter(|t| self.index.tags.iter().any(|d| &d.id == t) && seen.insert(t.clone()))
                .collect();
        }
        let item = item.clone();
        self.save()?;
        Ok(Some(item))
    }

    /// Remove an item. Its file is moved to .trash/ rather than deleted.
    pub fn delete(&mut self, id: &str) -> io::Result<Option<Deleted>> {
        let Some(pos) = self.index.items.iter().position(|i| i.id == id) else {
            return Ok(None);
        };
        let item = self.index.items.remove(pos);
        let src = self.root.join(&item.file);
        let mut trashed = None;
        if src.is_file() {
            let trash = self.root.join(TRASH_DIR);
            fs::create_dir_all(&trash)?;
            let stem = src.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let ext = ext_of(&src).unwrap_or_default();
            let dest = unique_path(&trash, &stem, &ext);
            fs::rename(&src, &dest)?;
            trashed = Some(format!("{TRASH_DIR}/{}", dest.file_name().unwrap().to_string_lossy()));
        }
        self.save()?;
        Ok(Some(Deleted { item, trashed }))
    }

    /// Put back a removed item (for undo): its file comes back from .trash/.
    pub fn restore(&mut self, mut item: Item, trashed: Option<&str>) -> io::Result<Item> {
        let invalid = |msg: &str| io::Error::new(io::ErrorKind::InvalidInput, msg.to_string());
        if self.index.items.iter().any(|i| i.id == item.id) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "that item is already on the board"));
        }
        let dir = match item.kind {
            Kind::Image => IMAGES_DIR,
            Kind::Text => TEXTS_DIR,
        };
        let name = Path::new(&item.file).file_name().ok_or_else(|| invalid("bad file name"))?.to_string_lossy().into_owned();
        if let Some(t) = trashed {
            let src = resolve_in(&self.root, t).filter(|p| p.starts_with(self.root.join(TRASH_DIR)) && p.is_file())
                .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the removed file is no longer in .trash"))?;
            let p = Path::new(&name);
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let ext = ext_of(p).unwrap_or_default();
            let dest = unique_path(&self.root.join(dir), &stem, &ext);
            fs::rename(&src, &dest)?;
            item.file = format!("{dir}/{}", dest.file_name().unwrap().to_string_lossy());
        } else if !self.root.join(dir).join(&name).is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the item's file is missing"));
        }
        item.tags.retain(|t| self.index.tags.iter().any(|d| &d.id == t));
        if !self.index.pages.iter().any(|p| p.id == item.page) {
            item.page = self.index.pages[0].id.clone();
        }
        self.index.items.push(item.clone());
        self.save()?;
        Ok(item)
    }

    // ---------- tags ----------

    /// Add a tag, or return the existing one with that name.
    pub fn add_tag(&mut self, name: &str, color: Option<TagColor>) -> io::Result<Tag> {
        let name = name.trim();
        if name.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a tag needs a name"));
        }
        if let Some(t) = self.index.tags.iter().find(|t| t.name.eq_ignore_ascii_case(name)) {
            return Ok(t.clone());
        }
        // No colour given: the next one in the palette.
        let color = color.unwrap_or(TagColor::ALL[(self.index.tags.len() + 1) % TagColor::ALL.len()]);
        let tag = Tag { id: new_id(), name: name.chars().take(40).collect(), color };
        self.index.tags.push(tag.clone());
        self.save()?;
        Ok(tag)
    }

    pub fn update_tag(&mut self, id: &str, name: Option<&str>, color: Option<TagColor>) -> io::Result<Option<Tag>> {
        let Some(tag) = self.index.tags.iter_mut().find(|t| t.id == id) else { return Ok(None) };
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            tag.name = n.chars().take(40).collect();
        }
        if let Some(c) = color {
            tag.color = c;
        }
        let tag = tag.clone();
        self.save()?;
        Ok(Some(tag))
    }

    /// Remove a tag, and take it off every item.
    pub fn delete_tag(&mut self, id: &str) -> io::Result<bool> {
        let before = self.index.tags.len();
        self.index.tags.retain(|t| t.id != id);
        if self.index.tags.len() == before {
            return Ok(false);
        }
        for item in &mut self.index.items {
            item.tags.retain(|t| t != id);
        }
        self.save()?;
        Ok(true)
    }

    // ---------- pages ----------

    fn page_name(&self, name: &str, except: Option<&str>) -> io::Result<String> {
        let name: String = name.trim().chars().take(60).collect();
        if name.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a page needs a name"));
        }
        if self.index.pages.iter().any(|p| Some(p.id.as_str()) != except && p.name.eq_ignore_ascii_case(&name)) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("there's already a page called \"{name}\"")));
        }
        Ok(name)
    }

    pub fn add_page(&mut self, name: &str) -> io::Result<Page> {
        let page = Page { id: new_id(), name: self.page_name(name, None)? };
        self.index.pages.push(page.clone());
        self.save()?;
        Ok(page)
    }

    pub fn rename_page(&mut self, id: &str, name: &str) -> io::Result<Option<Page>> {
        let Some(pos) = self.index.pages.iter().position(|p| p.id == id) else { return Ok(None) };
        let name = self.page_name(name, Some(id))?;
        self.index.pages[pos].name = name;
        let page = self.index.pages[pos].clone();
        self.save()?;
        Ok(Some(page))
    }

    /// Delete a page and everything on it (files go to .trash/). The last page can't be deleted.
    pub fn delete_page(&mut self, id: &str) -> io::Result<Option<usize>> {
        if !self.index.pages.iter().any(|p| p.id == id) {
            return Ok(None);
        }
        if self.index.pages.len() == 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a board needs at least one page"));
        }
        let ids: Vec<String> = self.index.items.iter().filter(|i| i.page == id).map(|i| i.id.clone()).collect();
        for item in &ids {
            self.delete(item)?;
        }
        self.index.pages.retain(|p| p.id != id);
        self.save()?;
        Ok(Some(ids.len()))
    }

    // ---------- generations ----------

    pub fn log_generation(&mut self, g: Generation) -> io::Result<()> {
        self.index.generations.push(g);
        self.save()
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let c = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}{:04x}", c & 0xffff)
}

fn hidden(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

fn ext_of(p: &Path) -> Option<String> {
    p.extension().map(|e| e.to_string_lossy().to_lowercase())
}

fn has_ext(p: &Path, exts: &[&str]) -> bool {
    ext_of(p).is_some_and(|e| exts.contains(&e.as_str()))
}

/// Turn arbitrary text into a safe, readable file stem.
fn sanitize(s: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(50).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { fallback.to_string() } else { out }
}

fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    p
}

/// Detect the image format from its first bytes; returns a file extension.
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("gif")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else if b.len() > 12 && &b[4..8] == b"ftyp" && (&b[8..12] == b"avif" || &b[8..12] == b"avis") {
        Some("avif")
    } else if b.len() > 26 && b.starts_with(b"BM") {
        Some("bmp")
    } else if b.len() > 6 && b.starts_with(&[0, 0, 1, 0]) {
        Some("ico")
    } else {
        let head = String::from_utf8_lossy(&b[..b.len().min(2048)]).to_lowercase();
        (head.trim_start().starts_with('<') && head.contains("<svg")).then_some("svg")
    }
}

pub fn mime_for(path: &Path) -> &'static str {
    match ext_of(path).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        Some("svg") => "image/svg+xml",
        Some("md" | "txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Path for showing to the user (strips Windows' `\\?\` verbatim prefix).
pub fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or_else(|| s.into_owned())
}

/// Summary of a board for the home screen, read without opening it.
pub struct Peek {
    pub count: usize,
    pub previews: Vec<String>,
}

pub fn peek(dir: &Path) -> Option<Peek> {
    let index: Index = serde_json::from_str(&fs::read_to_string(dir.join(INDEX_FILE)).ok()?).ok()?;
    let mut images: Vec<&Item> = index.items.iter().filter(|i| i.kind == Kind::Image).collect();
    images.sort_by_key(|i| std::cmp::Reverse(i.z));
    Some(Peek {
        count: index.items.len(),
        previews: images.iter().take(4).map(|i| i.file.clone()).collect(),
    })
}

/// Resolve `rel` inside `root`, refusing anything that escapes it.
pub fn resolve_in(root: &Path, rel: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let p = root.join(rel).canonicalize().ok()?;
    (p.starts_with(&root) && p.is_file()).then_some(p)
}
