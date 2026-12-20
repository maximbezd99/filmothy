//! A board is a folder on disk:
//!
//!   <folder>/moodboard.json   index of every item (position, size, caption...)
//!   <folder>/images/          image files
//!   <folder>/videos/          video files
//!   <folder>/texts/           text references, one .md file each
//!   <folder>/.posters/        a still from each video (made by the browser)
//!   <folder>/.trash/          files of deleted items (recoverable by hand)

use crate::probe::{sniff_video, video_info};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, atomic::{AtomicU64, Ordering}},
    time::{SystemTime, UNIX_EPOCH},
};

pub const INDEX_FILE: &str = "moodboard.json";
pub const IMAGES_DIR: &str = "images";
pub const VIDEOS_DIR: &str = "videos";
pub const TEXTS_DIR: &str = "texts";
pub const POSTERS_DIR: &str = ".posters";
pub const TRASH_DIR: &str = ".trash";

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"];
const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov", "webm"];
const TEXT_EXTS: &[&str] = &["md", "txt"];

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Video,
    Text,
}

impl Kind {
    /// The board's subfolder for this kind's files.
    fn dir(self) -> &'static str {
        match self {
            Kind::Image => IMAGES_DIR,
            Kind::Video => VIDEOS_DIR,
            Kind::Text => TEXTS_DIR,
        }
    }

    /// How wide a new item is, unless asked otherwise.
    pub fn default_width(self) -> f64 {
        match self {
            Kind::Image => 300.0,
            Kind::Video => 400.0,
            Kind::Text => 320.0,
        }
    }
}

/// Something on the board: an image, a video or a piece of text.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    /// Path relative to the board folder, always with `/` separators.
    /// Items with the same file are one thing shown on several pages: only
    /// their place, size and font size differ (see `Board::share`).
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
    /// Caption shown under an image or video.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
    /// Where the item came from (URL), if it was downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// When it was added (Unix seconds).
    #[serde(default)]
    pub added: u64,
    /// Natural pixel size of an image or video (unknown for some formats, e.g. SVG).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iw: Option<u32>,
    /// Natural pixel height of an image or video.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ih: Option<u32>,
    /// Length of a video, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// A still from a video, relative to the board folder (once a browser has made one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    /// `disabled` items stay on the board but should be ignored.
    #[serde(default, skip_serializing_if = "Priority::is_default")]
    pub priority: Priority,
    /// Ids of the board's tags on this item (see the board's `tags`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// For generated images and videos: how it was made.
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
    // (older boards may still have "prioritized" items: regular ones now)
    #[default]
    #[serde(alias = "prioritized")]
    Default,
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
    /// Assistants (MCP) don't get items with this tag unless they ask for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip: bool,
}

/// A rectangle on a page that gives its tag to everything in it (an item is in
/// it when its middle is). Nothing is written on the items: which tags they get
/// this way is worked out whenever they're looked at.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Zone {
    pub id: String,
    /// Id of the page it's on.
    pub page: String,
    /// Id of the tag it gives.
    pub tag: String,
    /// Left edge, in canvas px.
    pub x: f64,
    /// Top edge, in canvas px.
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Zone {
    fn has(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

/// Changes to a zone. Only the fields given are changed.
#[derive(Deserialize, Default, ToSchema)]
pub struct ZonePatch {
    /// Left edge, in canvas px.
    pub x: Option<f64>,
    /// Top edge, in canvas px.
    pub y: Option<f64>,
    /// Width, in canvas px.
    pub w: Option<f64>,
    /// Height, in canvas px.
    pub h: Option<f64>,
    /// The tag it gives (name or id; created if there's none by that name).
    pub tag: Option<String>,
    /// Move everything in the zone along with it.
    #[serde(default)]
    pub move_items: bool,
    /// Move just these items along with it (ids), whatever else is in it.
    pub items: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum GenerationStatus {
    Ok,
    Failed,
    /// Still being made (videos: they take minutes).
    Running,
}

/// What a generation makes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Media {
    #[default]
    Image,
    Video,
}

impl Media {
    fn is_image(&self) -> bool {
        *self == Media::Image
    }
}

/// Where a video that's being made goes on the board. Kept on its generation
/// until it arrives (or, if it failed, until that's dismissed), and shown on
/// the board as a placeholder.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Job {
    /// Where OpenRouter reports on the job.
    pub polling_url: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub page: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
}

/// A reference image given to a generation.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct GenRef {
    /// The copy that was sent, relative to the board folder (e.g. `.refs/1a2b….jpg`).
    pub file: String,
    /// The board item it came from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The link it was downloaded from (only in older records: now they all
    /// come from the board).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// For videos: what the image was used as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RefRole>,
}

/// What a video does with an image it's given.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RefRole {
    /// The video starts on exactly this image.
    FirstFrame,
    /// The video ends on exactly this image.
    LastFrame,
    /// Guides what the video looks like: a character, an object, a style.
    Reference,
}

/// One generation: kept in the board's generation log, and on the image or
/// video it produced.
#[derive(Serialize, Deserialize, Clone, Debug, ToSchema)]
pub struct Generation {
    pub id: String,
    /// `image` (left out) or `video`.
    #[serde(default, skip_serializing_if = "Media::is_image")]
    pub media: Media,
    pub status: GenerationStatus,
    pub prompt: String,
    /// OpenRouter model id.
    pub model: String,
    /// The model's display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Videos: the resolution asked for, e.g. `720p`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// Videos: the length asked for, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    /// Videos: whether it was asked for with sound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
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
    /// Pixel size of the result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The item it produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Reference images the model was given, in order. Each is a copy kept in
    /// the board's `.refs` folder, so the record stays whole even if the
    /// original is deleted. For a video: its first frame, then its last frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<GenRef>,
    /// While a video is being made (or failed and not dismissed): its place on the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
}

impl Item {
    /// Displayed height, when it can be known without rendering (images and videos).
    pub fn height(&self) -> Option<f64> {
        match (self.kind, self.iw, self.ih) {
            (Kind::Image | Kind::Video, Some(iw), Some(ih)) if iw > 0 => Some(self.w * ih as f64 / iw as f64),
            _ => None,
        }
    }

    /// Its height, guessed where only a browser knows it exactly (`text`: of a
    /// text item). The page guesses the same way: see `roughHeight` in zones.js.
    pub fn rough_height(&self, text: &str) -> f64 {
        if self.kind != Kind::Text {
            return self.height().unwrap_or(self.w);
        }
        let font = self.font.unwrap_or(28.0);
        let lines: f64 = text.split('\n').map(|l| (l.encode_utf16().count() as f64 * font * 0.5 / self.w).ceil().max(1.0)).sum();
        lines * font * 1.2 + 4.0
    }
}

/// The one of `others` that was there first, if that was before `item`.
pub fn oldest<'a>(item: &Item, others: &[&'a Item]) -> Option<&'a Item> {
    let age = |i: &Item| (i.id.len(), i.id.clone());
    others.iter().copied().min_by_key(|i| age(i)).filter(|i| age(i) < age(item))
}

/// Changes every time any board is modified, opened or closed, so clients can
/// cheaply tell whether they need to reload.
/// Starts at the time (in ms), so it's higher than any from before the app was restarted.
static REV: LazyLock<AtomicU64> = LazyLock::new(|| AtomicU64::new(now().max(1) * 1000));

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
    /// Zones: rectangles that give their tag to what's in them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<Zone>,
    /// Every generation on this board, oldest first.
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
    /// Caption (images and videos). Empty string removes it.
    pub caption: Option<String>,
    /// New text (text items).
    pub text: Option<String>,
    pub priority: Option<Priority>,
    /// Tag ids, replacing the item's tags. Unknown ids are ignored.
    pub tags: Option<Vec<String>>,
    /// Move the item to this page (id or name).
    pub page: Option<String>,
    /// Move it to a free spot in this zone (its tag's name, or a zone's id).
    pub zone: Option<String>,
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
    /// Width, in canvas px (default 300 for images, 400 for videos, 320 for text).
    pub w: Option<f64>,
    /// Font size in px (text only, default 28).
    pub font: Option<f64>,
    /// Caption (images and videos).
    pub caption: Option<String>,
    /// Page to add it to (id or name). Default: the first page.
    pub page: Option<String>,
    /// Put it in a free spot in this zone (its tag's name, or a zone's id), instead of giving x and y.
    pub zone: Option<String>,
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
        fs::create_dir_all(root.join(VIDEOS_DIR))?;
        fs::create_dir_all(root.join(TEXTS_DIR))?;
        let index_path = root.join(INDEX_FILE);
        let is_new = !index_path.exists();
        let index = if is_new {
            Index { version: 1, items: vec![], tags: vec![], zones: vec![], generations: vec![], pages: vec![] }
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
        self.fill_video_sizes(false) || any
    }

    /// The same for videos. A file still being copied into the folder can't be
    /// read yet, so `rescan` tries recent ones again (`recent`).
    fn fill_video_sizes(&mut self, recent: bool) -> bool {
        let mut any = false;
        for item in self.index.items.iter_mut().filter(|i| i.kind == Kind::Video && i.iw.is_none()) {
            let path = self.root.join(&item.file);
            let age = || fs::metadata(&path).ok()?.modified().ok()?.elapsed().ok();
            if recent && age().is_some_and(|a| a.as_secs() > 600) {
                continue;
            }
            if let Some(v) = video_info(&path) {
                (item.iw, item.ih, item.seconds) = (Some(v.width), Some(v.height), v.seconds);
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
    /// - images and videos dropped straight into the board folder are moved into
    ///   images/ and videos/
    /// - files in images/, videos/ and texts/ that aren't indexed yet are added
    /// - items whose file was removed are dropped
    ///
    /// Returns whether anything changed (and saves if so).
    pub fn rescan(&mut self) -> io::Result<bool> {
        let mut changed = false;

        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            if !path.is_file() || hidden(&path) {
                continue;
            }
            let (dir, fallback) = if has_ext(&path, IMAGE_EXTS) {
                (IMAGES_DIR, "image")
            } else if has_ext(&path, VIDEO_EXTS) {
                (VIDEOS_DIR, "video")
            } else {
                continue;
            };
            let stem = sanitize(&path.file_stem().unwrap_or_default().to_string_lossy(), fallback);
            let ext = ext_of(&path).unwrap_or_default();
            let dest = unique_path(&self.root.join(dir), &stem, &ext);
            fs::rename(&path, dest)?;
        }

        let root = self.root.clone();
        let before = self.index.items.len();
        self.index.items.retain(|i| root.join(&i.file).is_file());
        changed |= self.index.items.len() != before;

        let known: HashSet<String> = self.index.items.iter().map(|i| i.file.clone()).collect();
        let mut found = vec![];
        for (dir, kind, exts) in [(IMAGES_DIR, Kind::Image, IMAGE_EXTS), (VIDEOS_DIR, Kind::Video, VIDEO_EXTS), (TEXTS_DIR, Kind::Text, TEXT_EXTS)] {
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
                    w: if kind == Kind::Text { 260.0 } else { 300.0 },
                    z,
                    font: None,
                    caption: String::new(),
                    source: None,
                    added: now(),
                    iw: size.as_ref().map(|s| s.width as u32),
                    ih: size.as_ref().map(|s| s.height as u32),
                    seconds: None,
                    poster: None,
                    priority: Priority::Default,
                    tags: vec![],
                    generation: None,
                    page: self.index.pages.first().map(|p| p.id.clone()).unwrap_or_else(default_page_id),
                });
                z += 1;
            }
            changed = true;
        }
        changed |= self.fill_video_sizes(true);

        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    /// Add an image or a video (which one is told from the bytes).
    pub fn add_media(&mut self, bytes: &[u8], name_hint: &str, place: Place, source: Option<String>) -> io::Result<Item> {
        let (kind, ext) = sniff_image(bytes).map(|e| (Kind::Image, e))
            .or_else(|| sniff_video(bytes).map(|e| (Kind::Video, e)))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "that file is not a supported image or video"))?;
        let stem = Path::new(name_hint)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.page_for(place.page.as_deref())?;   // (it exists)
        let fallback = if kind == Kind::Video { "video" } else { "image" };
        let dir = kind.dir();
        let dest = unique_path(&self.root.join(dir), &sanitize(&stem, fallback), ext);
        fs::write(&dest, bytes)?;
        let (size, seconds) = if kind == Kind::Video {
            let v = video_info(&dest);
            (v.map(|v| (v.width, v.height)), v.and_then(|v| v.seconds))
        } else {
            (imagesize::blob_size(bytes).ok().map(|s| (s.width as u32, s.height as u32)), None)
        };
        let w = place.w.unwrap_or(kind.default_width()).max(20.0);
        let h = size.map_or(w, |(iw, ih)| w * ih as f64 / iw.max(1) as f64);
        let place = self.settle(place, w, h).inspect_err(|_| { let _ = fs::remove_file(&dest); })?;
        let page = self.page_for(place.page.as_deref())?;
        let (x, y) = self.place(&place, w, &page);
        let item = Item {
            id: new_id(),
            kind,
            file: format!("{dir}/{}", dest.file_name().unwrap().to_string_lossy()),
            x,
            y,
            w,
            z: self.next_z(),
            font: None,
            caption: place.caption.unwrap_or_default().trim().to_string(),
            source,
            added: now(),
            iw: size.map(|s| s.0),
            ih: size.map(|s| s.1),
            seconds,
            poster: None,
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
        let w = place.w.unwrap_or(Kind::Text.default_width()).max(20.0);
        let font = place.font.filter(|f| *f > 0.0).unwrap_or(28.0);
        let lines: f64 = text.split('\n').map(|l| (l.chars().count() as f64 * font * 0.5 / w).ceil().max(1.0)).sum();
        let place = self.settle(place, w, lines * font * 1.2 + 4.0)?;
        let page = self.page_for(place.page.as_deref())?;
        let words: Vec<&str> = text.split_whitespace().take(6).collect();
        let stem = sanitize(&words.join("-").to_lowercase(), "note");
        let dest = unique_path(&self.root.join(TEXTS_DIR), &stem, "md");
        fs::write(&dest, text)?;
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
            seconds: None,
            poster: None,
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
    /// For something to be put in a zone: the same, with a free spot in it
    /// filled in. (`h` is how high it will be, about.)
    pub fn settle(&self, place: Place, w: f64, h: f64) -> io::Result<Place> {
        let Some(key) = place.zone.as_deref().map(str::trim).filter(|z| !z.is_empty()) else { return Ok(place) };
        if place.x.is_some() && place.y.is_some() {
            return Ok(Place { zone: None, ..place });
        }
        let page = place.page.as_deref().map(|p| self.page_for(Some(p))).transpose()?;
        let tag = self.find_tag(key).map(|t| t.id.as_str());
        let zones: Vec<&Zone> = self.index.zones.iter()
            .filter(|z| (z.id == key || Some(z.tag.as_str()) == tag) && page.as_ref().is_none_or(|p| *p == z.page)).collect();
        let invalid = |msg: String| io::Error::new(io::ErrorKind::InvalidInput, msg);
        if zones.is_empty() {
            return Err(invalid(format!("there's no zone \"{key}\"{}", if page.is_some() { " on that page" } else { "" })));
        }
        let (zone, (x, y)) = zones.into_iter().find_map(|z| self.free_spot(z, w, h).map(|at| (z, at)))
            .ok_or_else(|| invalid(format!("there's no free spot of {w:.0}x{h:.0} in the zone \"{key}\": make it larger, or give x and y")))?;
        Ok(Place { x: Some(x), y: Some(y), page: Some(zone.page.clone()), zone: None, ..place })
    }

    /// The same for something that's paid for already: if there's no room (any
    /// more), it goes beside everything else.
    pub fn settle_anyway(&self, place: Place, w: f64, h: f64) -> Place {
        let mut plain = Place { zone: None, ..place.clone() };
        self.settle(place, w, h).unwrap_or_else(|_| {
            plain.page = plain.page.filter(|p| self.find_page(p).is_some());
            plain
        })
    }

    /// The first spot (from the top left) in a zone where something fits without
    /// covering anything or getting into a zone inside this one.
    fn free_spot(&self, zone: &Zone, w: f64, h: f64) -> Option<(f64, f64)> {
        const GAP: f64 = 24.0;
        let (zx1, zy1) = (zone.x + zone.w, zone.y + zone.h);
        let items = self.index.items.iter().filter(|i| i.page == zone.page && i.x < zx1 && i.x + i.w > zone.x && i.y < zy1)
            .map(|i| {
                let text = if i.kind == Kind::Text { self.read_text(i) } else { String::new() };
                let caption = if i.caption.is_empty() { 0.0 } else { 30.0 };
                (i.x, i.y, i.x + i.w, i.y + i.rough_height(&text) + caption)
            });
        let jobs = self.index.generations.iter().filter_map(|g| g.job.as_ref()).filter(|j| j.page == zone.page)
            .map(|j| (j.x, j.y, j.x + j.w, j.y + j.h));
        let zones = self.index.zones.iter()
            .filter(|z| z.page == zone.page && z.tag != zone.tag && !(z.x <= zone.x && z.y <= zone.y && z.x + z.w >= zx1 && z.y + z.h >= zy1))
            .map(|z| (z.x, z.y, z.x + z.w, z.y + z.h));
        let taken: Vec<_> = items.chain(jobs).chain(zones).collect();
        // A spot is below something (or at the top), and right of something (or at the left).
        let mut ys: Vec<f64> = taken.iter().map(|b| b.3 + GAP).chain([zone.y + GAP]).filter(|y| *y >= zone.y + GAP && y + h <= zy1).collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup();
        for y in ys {
            let row: Vec<_> = taken.iter().filter(|b| b.1 < y + h + GAP && b.3 + GAP > y).collect();
            let mut x = zone.x + GAP;
            while x + w <= zx1 {
                match row.iter().filter(|b| b.0 < x + w + GAP && b.2 + GAP > x).map(|b| b.2 + GAP).reduce(f64::max) {
                    Some(next) => x = next,
                    None => return Some((x.round(), y.round())),
                }
            }
        }
        None
    }

    fn place(&self, place: &Place, _w: f64, page: &str) -> (f64, f64) {
        if let (Some(x), Some(y)) = (place.x, place.y) {
            return (x, y);
        }
        // (videos still being made have a place too)
        let jobs = self.index.generations.iter().filter_map(|g| g.job.as_ref()).filter(|j| j.page == page);
        let taken: Vec<(f64, f64)> = self.index.items.iter().filter(|i| i.page == page)
            .map(|i| (i.x + i.w, i.y))
            .chain(jobs.map(|j| (j.x + j.w, j.y)))
            .collect();
        if taken.is_empty() {
            return (place.x.unwrap_or(0.0), place.y.unwrap_or(0.0));
        }
        let right = taken.iter().map(|t| t.0).fold(f64::NEG_INFINITY, f64::max);
        let top = taken.iter().map(|t| t.1).fold(f64::INFINITY, f64::min);
        (place.x.unwrap_or(right + 60.0), place.y.unwrap_or(top))
    }

    pub fn update(&mut self, id: &str, mut patch: ItemPatch) -> io::Result<Option<Item>> {
        let root = self.root.clone();
        let Some(now) = self.index.items.iter().find(|i| i.id == id) else { return Ok(None) };
        if let Some(key) = patch.zone.take() {
            let text = if now.kind == Kind::Text { self.read_text(now) } else { String::new() };
            let here = self.zone_tags(now, &text);
            // (already in it: it stays where it is)
            if !self.find_tag(&key).is_some_and(|t| here.contains(&t.id)) {
                let w = patch.w.unwrap_or(now.w);
                let place = Place { x: patch.x, y: patch.y, page: patch.page.take(), zone: Some(key), ..Default::default() };
                let at = self.settle(place, w, Item { w, ..now.clone() }.rough_height(&text))?;
                (patch.x, patch.y, patch.page) = (at.x, at.y, at.page);
            }
        }
        let page = match patch.page.as_deref() {
            Some(key) => {
                let page = self.page_without(now, key)?;
                if page != now.page && self.original(now).is_some() {
                    return Err(io::Error::new(io::ErrorKind::InvalidInput, "a reference can't be moved to another page: move the original, or add a reference there"));
                }
                Some(page)
            }
            None => None,
        };
        let item = self.index.items.iter_mut().find(|i| i.id == id).unwrap();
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
        if let Some(page) = page { item.page = page; }
        if let Some(tags) = patch.tags {
            let mut seen = HashSet::new();
            item.tags = tags
                .into_iter()
                .filter(|t| self.index.tags.iter().any(|d| &d.id == t) && seen.insert(t.clone()))
                .collect();
        }
        let item = item.clone();
        self.share(&item);
        self.save()?;
        Ok(Some(item))
    }

    // ---------- one item on several pages ----------

    /// The same thing's other places on the board.
    pub fn others<'a>(&'a self, item: &'a Item) -> impl Iterator<Item = &'a Item> {
        self.index.items.iter().filter(|i| i.file == item.file && i.id != item.id)
    }

    /// For a reference: the item it's a reference to, wherever that is now.
    /// The original is simply the one that was there first (ids grow with
    /// time), so if it's deleted, the oldest reference takes over.
    pub fn original<'a>(&'a self, item: &'a Item) -> Option<&'a Item> {
        oldest(item, &self.others(item).collect::<Vec<_>>())
    }

    /// Give an item's other places everything that isn't about the place itself.
    fn share(&mut self, from: &Item) {
        for i in self.index.items.iter_mut().filter(|i| i.file == from.file && i.id != from.id) {
            *i = Item { id: i.id.clone(), page: i.page.clone(), x: i.x, y: i.y, w: i.w, z: i.z, font: i.font, ..from.clone() };
        }
    }

    /// The id of a page for this item, which mustn't be there already under another id.
    fn page_without(&self, item: &Item, key: &str) -> io::Result<String> {
        let invalid = |msg: String| io::Error::new(io::ErrorKind::InvalidInput, msg);
        let page = self.find_page(key).ok_or_else(|| invalid(format!("there's no page called \"{}\"", key.trim())))?;
        if self.others(item).any(|i| i.page == page.id) {
            return Err(invalid(format!("it's already on the page \"{}\"", page.name)));
        }
        Ok(page.id.clone())
    }

    /// Show an item on one more page. Nothing is copied: the new item has the
    /// same file, and its own place and size.
    pub fn show_on_page(&mut self, id: &str, place: Place) -> io::Result<Option<Item>> {
        let Some(item) = self.index.items.iter().find(|i| i.id == id).cloned() else { return Ok(None) };
        let invalid = |msg: &str| io::Error::new(io::ErrorKind::InvalidInput, msg.to_string());
        let w = place.w.unwrap_or(item.w).max(20.0);
        let text = if item.kind == Kind::Text { self.read_text(&item) } else { String::new() };
        let place = self.settle(place, w, Item { w, ..item.clone() }.rough_height(&text))?;
        let page = self.page_without(&item, place.page.as_deref().ok_or_else(|| invalid("say which page to show it on"))?)?;
        if page == item.page {
            return Err(invalid("it's already on that page"));
        }
        let (x, y) = self.place(&place, w, &page);
        let font = place.font.filter(|f| *f > 0.0).map(|f| f.clamp(6.0, 400.0)).or(item.font);
        let new = Item { id: new_id(), page, x, y, w, z: self.next_z(), font, ..item };
        self.index.items.push(new.clone());
        self.save()?;
        Ok(Some(new))
    }

    /// Remove an item. Its file is moved to .trash/ rather than deleted, and
    /// stays where it is while the item is on another page too.
    pub fn delete(&mut self, id: &str) -> io::Result<Option<Deleted>> {
        let Some(pos) = self.index.items.iter().position(|i| i.id == id) else {
            return Ok(None);
        };
        let item = self.index.items.remove(pos);
        let src = self.root.join(&item.file);
        let mut trashed = None;
        let other = self.others(&item).next().map(|i| i.id.clone());
        if let Some(other) = &other {
            // What was made with it, or is it, is still on the board: there.
            let records = self.index.generations.iter_mut().chain(self.index.items.iter_mut().filter_map(|i| i.generation.as_mut()));
            for g in records {
                for id in g.item.iter_mut().chain(g.references.iter_mut().filter_map(|r| r.item.as_mut())) {
                    if *id == item.id { *id = other.clone(); }
                }
            }
        }
        if other.is_none() && src.is_file() {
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
        let dir = item.kind.dir();
        let name = Path::new(&item.file).file_name().ok_or_else(|| invalid("bad file name"))?.to_string_lossy().into_owned();
        let other = self.others(&item).next().cloned();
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
        } else if let Some(now) = other {
            // It stayed on another page, and may have been changed there since.
            if now.added != item.added {
                return Err(io::Error::new(io::ErrorKind::NotFound, "the item's file is missing"));
            }
            item = Item { id: item.id, page: item.page, x: item.x, y: item.y, w: item.w, z: item.z, font: item.font, ..now };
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
        let tag = Tag { id: new_id(), name: name.chars().take(40).collect(), color, skip: false };
        self.index.tags.push(tag.clone());
        self.save()?;
        Ok(tag)
    }

    /// Find a tag by id or (case-insensitive) name.
    pub fn find_tag(&self, key: &str) -> Option<&Tag> {
        let key = key.trim();
        self.index.tags.iter().find(|t| t.id == key).or_else(|| self.index.tags.iter().find(|t| t.name.eq_ignore_ascii_case(key)))
    }

    pub fn update_tag(&mut self, id: &str, name: Option<&str>, color: Option<TagColor>, skip: Option<bool>) -> io::Result<Option<Tag>> {
        let Some(tag) = self.index.tags.iter_mut().find(|t| t.id == id) else { return Ok(None) };
        if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
            tag.name = n.chars().take(40).collect();
        }
        if let Some(c) = color {
            tag.color = c;
        }
        tag.skip = skip.unwrap_or(tag.skip);
        let tag = tag.clone();
        self.save()?;
        Ok(Some(tag))
    }

    /// Remove a tag: take it off every item, and remove its zones.
    pub fn delete_tag(&mut self, id: &str) -> io::Result<bool> {
        let before = self.index.tags.len();
        self.index.tags.retain(|t| t.id != id);
        if self.index.tags.len() == before {
            return Ok(false);
        }
        for item in &mut self.index.items {
            item.tags.retain(|t| t != id);
        }
        self.index.zones.retain(|z| z.tag != id);
        self.save()?;
        Ok(true)
    }

    // ---------- zones ----------

    /// Where an item counts as being (`text`: of a text item).
    fn middle(item: &Item, text: &str) -> (f64, f64) {
        (item.x + item.w / 2.0, item.y + item.rough_height(text) / 2.0)
    }

    /// Ids of the tags an item gets from the zones it's in.
    pub fn zone_tags(&self, item: &Item, text: &str) -> Vec<String> {
        let at = Board::middle(item, text);
        let mut tags: Vec<String> = vec![];
        for z in self.index.zones.iter().filter(|z| z.page == item.page && z.has(at)) {
            if !tags.contains(&z.tag) {
                tags.push(z.tag.clone());
            }
        }
        tags
    }

    fn items_in(&self, zone: &Zone) -> Vec<String> {
        self.index.items.iter().filter(|i| i.page == zone.page)
            .filter(|i| zone.has(Board::middle(i, &if i.kind == Kind::Text { self.read_text(i) } else { String::new() })))
            .map(|i| i.id.clone()).collect()
    }

    /// The tag a zone should have: by id or name, made if there's none yet.
    fn zone_tag(&mut self, key: &str) -> io::Result<String> {
        match self.find_tag(key) {
            Some(t) => Ok(t.id.clone()),
            None => Ok(self.add_tag(key, None)?.id),
        }
    }

    /// `id`: the one it had, when it's put back (undo).
    pub fn add_zone(&mut self, tag: &str, page: Option<&str>, at: [f64; 4], id: Option<String>) -> io::Result<Zone> {
        let invalid = |msg: &str| io::Error::new(io::ErrorKind::InvalidInput, msg.to_string());
        let [x, y, w, h] = at;
        if !at.iter().all(|v| v.is_finite()) || w < 20.0 || h < 20.0 {
            return Err(invalid("a zone is at least 20 by 20 px"));
        }
        if id.as_ref().is_some_and(|id| self.index.zones.iter().any(|z| &z.id == id)) {
            return Err(invalid("that zone is still there"));
        }
        let page = self.page_for(page)?;
        let zone = Zone { id: id.unwrap_or_else(new_id), page, tag: self.zone_tag(tag)?, x, y, w, h };
        self.index.zones.push(zone.clone());
        self.save()?;
        Ok(zone)
    }

    pub fn update_zone(&mut self, id: &str, p: ZonePatch) -> io::Result<Option<Zone>> {
        let Some(n) = self.index.zones.iter().position(|z| z.id == id) else { return Ok(None) };
        let old = self.index.zones[n].clone();
        let mut zone = Zone {
            x: p.x.unwrap_or(old.x), y: p.y.unwrap_or(old.y),
            w: p.w.unwrap_or(old.w).max(20.0), h: p.h.unwrap_or(old.h).max(20.0), ..old.clone()
        };
        if let Some(t) = &p.tag {
            zone.tag = self.zone_tag(t)?;
        }
        let along: HashSet<String> = p.items.unwrap_or_else(|| if p.move_items { self.items_in(&old) } else { vec![] }).into_iter().collect();
        for i in self.index.items.iter_mut().filter(|i| i.page == old.page && along.contains(&i.id)) {
            i.x += zone.x - old.x;
            i.y += zone.y - old.y;
        }
        self.index.zones[n] = zone.clone();
        self.save()?;
        Ok(Some(zone))
    }

    /// Remove a zone (what's in it stays, without the zone's tag).
    pub fn delete_zone(&mut self, id: &str) -> io::Result<bool> {
        let before = self.index.zones.len();
        self.index.zones.retain(|z| z.id != id);
        if self.index.zones.len() == before {
            return Ok(false);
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
        self.index.zones.retain(|z| z.page != id);
        self.save()?;
        Ok(Some(ids.len()))
    }

    // ---------- generations ----------

    pub fn log_generation(&mut self, g: Generation) -> io::Result<()> {
        self.index.generations.push(g);
        self.save()
    }

    /// The page and position for something that will be added later.
    pub fn reserve(&self, place: &Place, w: f64, h: f64) -> io::Result<(String, f64, f64)> {
        let place = &self.settle(place.clone(), w, h)?;
        let page = self.page_for(place.page.as_deref())?;
        let (x, y) = self.place(place, w, &page);
        Ok((page, x, y))
    }

    /// Keep a still of a video, made by the browser.
    pub fn set_poster(&mut self, id: &str, jpeg: &[u8]) -> io::Result<Option<Item>> {
        let Some(item) = self.index.items.iter_mut().find(|i| i.id == id) else { return Ok(None) };
        if item.kind != Kind::Video || sniff_image(jpeg) != Some("jpg") {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a poster is a JPEG, for a video"));
        }
        // Several open pages may send one: the first is enough.
        if item.poster.as_ref().is_some_and(|p| self.root.join(p).is_file()) {
            return Ok(Some(item.clone()));
        }
        fs::create_dir_all(self.root.join(POSTERS_DIR))?;
        let rel = format!("{POSTERS_DIR}/{}.jpg", sanitize(&item.id, "video"));
        fs::write(self.root.join(&rel), jpeg)?;
        item.poster = Some(rel);
        let item = item.clone();
        self.share(&item);
        self.save()?;
        Ok(Some(item))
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
        // (.mov too: browsers play it when it's called MP4)
        Some("mp4" | "m4v" | "mov") => "video/mp4",
        Some("webm") => "video/webm",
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
    // A picture for each image and video (a video's still).
    // (something on several pages counts once)
    let mut seen = HashSet::new();
    let items: Vec<&Item> = index.items.iter().filter(|i| seen.insert(&i.file)).collect();
    let mut images: Vec<(i64, &String)> = items.iter().filter_map(|i| match i.kind {
        Kind::Image => Some((i.z, &i.file)),
        Kind::Video => i.poster.as_ref().map(|p| (i.z, p)),
        Kind::Text => None,
    }).collect();
    images.sort_by_key(|i| std::cmp::Reverse(i.0));
    Some(Peek {
        count: items.len(),
        previews: images.iter().take(4).map(|i| i.1.clone()).collect(),
    })
}

/// Resolve `rel` inside `root`, refusing anything that escapes it.
pub fn resolve_in(root: &Path, rel: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let p = root.join(rel).canonicalize().ok()?;
    (p.starts_with(&root) && p.is_file()).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_item_on_two_pages() {
        let dir = std::env::temp_dir().join(format!("moodboard-test-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let mut b = Board::open(&dir).unwrap();
        let on = |page: &str| Place { page: Some(page.into()), ..Default::default() };
        let second = b.add_page("Second").unwrap().id;
        let third = b.add_page("Third").unwrap().id;
        let a = b.add_text("hello", Place { x: Some(5.0), y: Some(6.0), ..Default::default() }).unwrap();
        let c = b.show_on_page(&a.id, on("second")).unwrap().unwrap();
        assert!(c.file == a.file && c.id != a.id && c.page == second);
        // once per page, however it gets there
        assert!(b.show_on_page(&a.id, on("Second")).is_err() && b.show_on_page(&c.id, on("Second")).is_err() && b.show_on_page(&a.id, on("Default")).is_err());
        assert!(b.update(&a.id, ItemPatch { page: Some("Second".into()), ..Default::default() }).is_err());
        // the original can move to any page without one, and its references stay what they are
        assert!(b.original(&a).is_none() && b.original(&c).unwrap().id == a.id);
        assert!(b.update(&c.id, ItemPatch { page: Some("Third".into()), ..Default::default() }).is_err());
        b.update(&a.id, ItemPatch { page: Some("Third".into()), ..Default::default() }).unwrap();
        assert!(b.original(&c).is_some_and(|o| o.id == a.id && o.page == third));
        b.update(&a.id, ItemPatch { page: Some("Default".into()), ..Default::default() }).unwrap();
        // the place is its own, the rest is shared
        b.update(&c.id, ItemPatch { x: Some(900.0), w: Some(50.0), caption: Some("both".into()), priority: Some(Priority::Disabled), text: Some("new".into()), ..Default::default() }).unwrap();
        let find = |b: &Board, id: &str| b.index.items.iter().find(|i| i.id == id).cloned().unwrap();
        let a2 = find(&b, &a.id);
        assert!(a2.x == 5.0 && a2.w == a.w && a2.caption == "both" && a2.priority == Priority::Disabled && b.read_text(&a2) == "new");
        // looking through the folder, and opening it again, change nothing
        b.rescan().unwrap();
        assert_eq!(Board::open(&dir).unwrap().index.items.len(), 2);
        assert_eq!(peek(&dir).unwrap().count, 1);
        // the file goes with the last one only, and undo brings both back
        let first = b.delete(&a.id).unwrap().unwrap();
        assert!(first.trashed.is_none() && dir.join(&a.file).is_file());
        assert!(b.original(&find(&b, &c.id)).is_none());   // it took over
        b.update(&c.id, ItemPatch { caption: Some("later".into()), ..Default::default() }).unwrap();
        let last = b.delete(&c.id).unwrap().unwrap();
        assert!(last.trashed.is_some() && !dir.join(&a.file).is_file());
        assert!(b.restore(first.item.clone(), None).is_err());
        b.restore(last.item, last.trashed.as_deref()).unwrap();
        assert_eq!(b.restore(first.item, None).unwrap().caption, "later");
        assert_eq!(find(&b, &a.id).x, 5.0);
        assert!(b.original(&find(&b, &c.id)).is_some());   // and is a reference again
        // a page takes only its own
        b.show_on_page(&a.id, on(&third)).unwrap();
        b.delete_page(&second).unwrap();
        assert!(b.index.items.len() == 2 && dir.join(&a.file).is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn zones_tag_what_is_in_them() {
        let dir = std::env::temp_dir().join(format!("moodboard-zones-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let mut b = Board::open(&dir).unwrap();
        let at = |x: f64, y: f64| Place { x: Some(x), y: Some(y), w: Some(100.0), ..Default::default() };
        let a = b.add_text("in", at(10.0, 10.0)).unwrap();
        let out = b.add_text("out", at(960.0, 10.0)).unwrap();   // (its middle is past the edge)
        let z = b.add_zone("Film", None, [0.0, 0.0, 1000.0, 400.0], None).unwrap();
        let film = b.find_tag("film").unwrap().id.clone();
        let of = |b: &Board, id: &str| b.zone_tags(b.index.items.iter().find(|i| i.id == id).unwrap(), "in");
        assert_eq!(of(&b, &a.id), [film.clone()]);
        assert!(of(&b, &out.id).is_empty());
        assert!(a.tags.is_empty());

        // Put into the zone: free spots, not covering anything, nor in a zone inside it.
        b.add_zone("Inner", None, [300.0, 0.0, 600.0, 400.0], None).unwrap();
        let into = |w: f64| Place { w: Some(w), zone: Some("Film".into()), ..Default::default() };
        let n = b.add_text("one", into(100.0)).unwrap();
        assert!(n.x >= 134.0 && n.x + n.w <= 300.0 || n.y > 40.0, "{n:?}");
        assert_eq!(of(&b, &n.id), [film.clone()]);
        assert!(b.add_text("too wide", into(2000.0)).is_err());
        assert!(b.add_text("x", Place { zone: Some("nope".into()), ..Default::default() }).is_err());
        assert_eq!(b.settle_anyway(into(2000.0), 2000.0, 10.0).zone, None);
        let moved = b.update(&out.id, ItemPatch { zone: Some("Film".into()), ..Default::default() }).unwrap().unwrap();
        assert_eq!(of(&b, &moved.id), [film.clone()]);

        // Moved along, or not.
        b.update_zone(&z.id, ZonePatch { x: Some(5000.0), items: Some(vec![a.id.clone()]), ..Default::default() }).unwrap();
        assert_eq!(b.index.items.iter().find(|i| i.id == a.id).unwrap().x, 5010.0);
        assert!(of(&b, &n.id).is_empty());
        // It's all kept, and a tag takes its zones with it.
        let mut b = Board::open(&dir).unwrap();
        assert_eq!(b.index.zones.len(), 2);
        b.delete_tag(&film).unwrap();
        assert_eq!(b.index.zones.len(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
