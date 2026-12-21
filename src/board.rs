//! A board is a folder on disk:
//!
//!   <folder>/moodboard.json   index of every item (position, size, caption...)
//!   <folder>/images/          image files
//!   <folder>/videos/          video files
//!   <folder>/texts/           text references, one .md file each
//!   <folder>/.posters/        a still from a video the server can't read (made by the browser)
//!   <folder>/.frames/         keyframes of each video (see frames.rs)
//!   <folder>/.trash/          files of deleted items (recoverable by hand)

use crate::probe::{sniff_video, video_info};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, atomic::{AtomicU64, Ordering}},
    time::{SystemTime, UNIX_EPOCH},
};

pub const INDEX_FILE: &str = "moodboard.json";
pub const IMAGES_DIR: &str = "images";
pub const VIDEOS_DIR: &str = "videos";
pub const TEXTS_DIR: &str = "texts";
pub const POSTERS_DIR: &str = ".posters";
pub const FRAMES_DIR: &str = ".frames";
pub const TRASH_DIR: &str = ".trash";

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"];
const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov"];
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

    /// The extensions of the files it can be.
    fn exts(self) -> &'static [&'static str] {
        match self {
            Kind::Image => IMAGE_EXTS,
            Kind::Video => VIDEO_EXTS,
            Kind::Text => TEXT_EXTS,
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
    /// A still from a video, relative to the board folder: one of its
    /// keyframes, or for a video the server can't read, one a browser sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poster: Option<String>,
    /// A video's keyframes, taken by the server: stills where its picture
    /// changes. Empty: the server can't read this video. Missing: not taken yet.
    /// (`GET /api/board` leaves out all but empty lists.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<Vec<crate::frames::Keyframe>>,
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
    pub fn has(&self, (x, y): (f64, f64)) -> bool {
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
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
    /// A new item with nothing but its file, place and width.
    fn new(kind: Kind, file: String, (x, y): (f64, f64), w: f64, z: i64, page: String) -> Item {
        Item {
            id: new_id(), kind, file, x, y, w, z, font: None, caption: String::new(), source: None, added: now(),
            iw: None, ih: None, seconds: None, poster: None, frames: None, priority: Priority::Default, tags: vec![],
            generation: None, page,
        }
    }

    /// Displayed height, when it can be known without rendering (images and videos).
    pub fn height(&self) -> Option<f64> {
        match (self.kind, self.iw, self.ih) {
            (Kind::Image | Kind::Video, Some(iw), Some(ih)) if iw > 0 && ih > 0 => Some(self.w * ih as f64 / iw as f64),
            _ => None,
        }
    }

    /// Its height, guessed where only a browser knows it exactly (`text`: of a
    /// text item). The page guesses the same way: see `roughHeight` in zones.js.
    pub fn rough_height(&self, text: &str) -> f64 {
        match self.kind {
            Kind::Text => text_height(text, self.font.unwrap_or(28.0), self.w),
            _ => self.height().unwrap_or(self.w),
        }
    }
}

/// How high a text is about, in a font of `font` px in a box `w` wide: as
/// `linesOf` in app.js guesses it (a last line break makes no line of its own;
/// a line's length is counted in UTF-16 units, as JavaScript does).
pub fn text_height(text: &str, font: f64, w: f64) -> f64 {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: f64 = text.split('\n').map(|l| (l.encode_utf16().count() as f64 * font * 0.5 / w).ceil().max(1.0)).sum();
    lines * font * 1.2 + 4.0
}

/// The one of `others` that was there first, if that was before `item`.
pub fn oldest<'a>(item: &Item, others: &[&'a Item]) -> Option<&'a Item> {
    let id = oldest_id(&item.id, others.iter().map(|i| i.id.as_str()))?;
    others.iter().copied().find(|i| i.id == id)
}

/// Of the ids `others`, the one made first, if that was before `id` (ids grow with time).
pub fn oldest_id<'a>(id: &str, others: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let age = |i: &str| (i.len(), i.to_string());
    others.min_by_key(|i| age(i)).filter(|i| age(i) < age(id))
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
    /// Which way of choosing keyframes its videos' keyframes come from
    /// (`frames::VERSION`): older ones are taken again.
    #[serde(default)]
    pub frames_version: u32,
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
    /// What's known of its files (see `Files`).
    files: Mutex<Files>,
    /// What pages were sent last (see `views.rs`).
    pub views: Mutex<crate::views::Views>,
}

/// A file's size and modification time: when either changes, so did the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Stamp {
    len: u64,
    mtime: u128,
}

impl Stamp {
    fn of(meta: &fs::Metadata) -> Stamp {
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

/// What's known of the board's files, so that showing the board reads nothing
/// from disk: each file's stamp, and what the texts say. `rescan` looks at the
/// files again (about once a second) and notices those changed outside the app.
#[derive(Default)]
struct Files {
    stamps: crate::views::Map<String, Stamp>,
    texts: crate::views::Map<String, Arc<str>>,
}

impl Files {
    /// An item's file's stamp, and its text if it's a text: as last seen, or
    /// (`fresh`) as it is now.
    fn look(&mut self, root: &Path, item: &Item, fresh: bool) -> (Option<Stamp>, Option<Arc<str>>) {
        let Files { stamps, texts } = self;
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
                bump_rev();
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

    fn forget(&mut self, rel: &str) {
        self.stamps.remove(rel);
        self.texts.remove(rel);
    }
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
            Index { version: 1, items: vec![], tags: vec![], zones: vec![], generations: vec![], pages: vec![], frames_version: crate::frames::VERSION }
        } else {
            serde_json::from_str(&fs::read_to_string(&index_path)?).map_err(|e| {
                io::Error::new(io::ErrorKind::InvalidData, format!("{INDEX_FILE} is not valid: {e}"))
            })?
        };
        let mut board = Board { root, index, files: Default::default(), views: Default::default() };
        let paged = board.fix_pages();
        let changed = board.rescan()?;
        let filled = board.fill_image_sizes();
        let redo = board.redo_old_frames();
        if (is_new && !changed) || filled || paged || redo {
            board.save()?;
        }
        Ok(board)
    }

    /// Keyframes chosen in an older way are taken again (in the background;
    /// the posters stay until then). Videos that couldn't be read stay so.
    fn redo_old_frames(&mut self) -> bool {
        if self.index.frames_version >= crate::frames::VERSION {
            return false;
        }
        for item in &mut self.index.items {
            if item.frames.as_ref().is_some_and(|f| !f.is_empty()) {
                item.frames = None;
            }
        }
        self.index.frames_version = crate::frames::VERSION;
        true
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

    pub fn save(&mut self) -> io::Result<()> {
        let tmp = self.root.join(".moodboard.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&self.index)?)?;
        fs::rename(&tmp, self.root.join(INDEX_FILE))?;
        bump_rev();
        // (any change may have brought a video: added, found in the folder, generated, a board opened)
        crate::frames::kick(self);
        crate::search::kick();
        Ok(())
    }

    /// Resolve a relative path to a file inside the board, refusing anything
    /// that escapes the board folder.
    pub fn resolve(&self, rel: &str) -> Option<PathBuf> {
        resolve_in(&self.root, rel)
    }

    /// What a text item says. (Looked at again: one changed outside the app
    /// is read again, and pages hear of it.)
    pub fn read_text(&self, item: &Item) -> Arc<str> {
        self.look(item, true).1.unwrap_or_else(|| Arc::from(""))
    }

    /// What a text item says, as it was when its file was last looked at
    /// (`rescan` does about once a second, while a page is open).
    pub fn kept_text(&self, item: &Item) -> Arc<str> {
        self.look(item, false).1.unwrap_or_else(|| Arc::from(""))
    }

    /// What an item says if it's a text, or nothing.
    pub fn text_of(&self, item: &Item) -> Arc<str> {
        if item.kind == Kind::Text { self.read_text(item) } else { Arc::from("") }
    }

    /// A short tag that changes whenever an item's file does: `fresh`, looked at now.
    pub fn file_version(&self, item: &Item, fresh: bool) -> Option<String> {
        Some(self.stamp(item, fresh)?.version())
    }

    /// An item's file's stamp: as last seen, or (`fresh`) as it is now.
    pub fn stamp(&self, item: &Item, fresh: bool) -> Option<Stamp> {
        self.look(item, fresh).0
    }

    /// An item's file's stamp, and its text if it's a text: as last seen, or
    /// (`fresh`) as it is now.
    fn look(&self, item: &Item, fresh: bool) -> (Option<Stamp>, Option<Arc<str>>) {
        self.files.lock().unwrap().look(&self.root, item, fresh)
    }

    /// `look` at every item (as last seen), in order.
    pub fn kept_all(&self) -> Vec<(Option<Stamp>, Option<Arc<str>>)> {
        let mut files = self.files.lock().unwrap();
        self.index.items.iter().map(|i| files.look(&self.root, i, false)).collect()
    }

    /// The board wrote, moved or removed this file: what was known of it may be wrong.
    fn forget(&self, rel: &str) {
        self.files.lock().unwrap().forget(rel);
    }

    /// The items' files as they are now (`now`, from `rescan`): those changed
    /// outside the app are read again when needed. -> whether any had changed.
    fn restat(&mut self, now: HashMap<String, Stamp>) -> bool {
        let Files { stamps, texts } = self.files.get_mut().unwrap();
        let mut changed = false;
        for (f, s) in now {
            match stamps.get_mut(&f) {
                Some(old) if *old == s => {
                    // (some folders keep times to the second or two: a text
                    // written again just now, as long as before, looks the same)
                    if s.recent() {
                        if let Some(t) = texts.get_mut(&f) {
                            let now = fs::read(self.root.join(&f)).map(|b| String::from_utf8_lossy(&b).into_owned());
                            if now.as_deref().is_ok_and(|now| now != &**t) {
                                *t = Arc::from(now.unwrap());
                                changed = true;
                            }
                        }
                    }
                }
                Some(old) => {
                    *old = s;
                    texts.remove(&f);
                    changed = true;
                }
                None => { stamps.insert(f, s); }
            }
        }
        changed
    }

    pub fn next_z(&self) -> i64 {
        self.index.items.iter().map(|i| i.z).max().unwrap_or(0) + 1
    }

    /// Sync the index with what's actually on disk:
    /// - images and videos dropped straight into the board folder are moved into
    ///   images/ and videos/
    /// - files in images/, videos/ and texts/ that aren't indexed yet are added
    /// - items whose file was removed are dropped
    /// - files changed outside the app are read again
    ///
    /// Returns whether anything changed (and saves if so).
    pub fn rescan(&mut self) -> io::Result<bool> {
        self.move_dropped()?;
        self.apply(Listing::of(&self.root))
    }

    /// Move images and videos dropped straight into the board folder into
    /// images/ and videos/ (then `Listing::of` finds them there).
    pub fn move_dropped(&mut self) -> io::Result<()> {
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
        Ok(())
    }

    /// Bring the index in line with what `listing` found in the board's
    /// folders. (It may have been made a moment ago, without the board: what
    /// the board did since, it checks again.)
    pub fn apply(&mut self, listing: Listing) -> io::Result<bool> {
        let Listing { now, listed } = listing;
        let root = self.root.clone();
        let before = self.index.items.len();
        // (a file somewhere else, from an older board, is looked at on its own; so is one added since)
        let in_folders = |f: &str| [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR].iter().any(|d| f.strip_prefix(d).is_some_and(|r| r.starts_with('/') && !r[1..].contains('/')));
        let listable = |i: &Item| !in_folders(&i.file) || !hidden(Path::new(&i.file)) && has_ext(Path::new(&i.file), i.kind.exts());
        self.index.items.retain(|i| now.contains_key(&i.file) || listable(i) && root.join(&i.file).is_file());
        let mut changed = self.index.items.len() != before;

        let known: HashSet<&str> = self.index.items.iter().map(|i| i.file.as_str()).collect();
        // (one moved to the trash since isn't new)
        let found: Vec<(Kind, String)> = listed.into_iter().filter(|(_, rel)| !known.contains(rel.as_str()) && root.join(rel).is_file()).collect();
        if !found.is_empty() {
            // Lay new items out in a grid to the right of existing content.
            let start_x = self.index.items.iter().map(|i| i.x + i.w).fold(f64::NEG_INFINITY, f64::max);
            let start_x = if start_x.is_finite() { start_x + 80.0 } else { 0.0 };
            let start_y = self.index.items.iter().map(|i| i.y).fold(f64::INFINITY, f64::min);
            let start_y = if start_y.is_finite() { start_y } else { 0.0 };
            let mut z = self.next_z();
            let page = self.index.pages.first().map(|p| p.id.clone()).unwrap_or_else(default_page_id);
            for (n, (kind, rel)) in found.into_iter().enumerate() {
                let size = (kind == Kind::Image).then(|| imagesize::size(root.join(&rel)).ok()).flatten();
                let at = (start_x + (n % 4) as f64 * 340.0, start_y + (n / 4) as f64 * 340.0);
                let mut item = Item::new(kind, rel, at, if kind == Kind::Text { 260.0 } else { 300.0 }, z, page.clone());
                (item.iw, item.ih) = (size.as_ref().map(|s| s.width as u32), size.as_ref().map(|s| s.height as u32));
                self.index.items.push(item);
                z += 1;
            }
            changed = true;
        }
        changed |= self.fill_video_sizes(true);

        if changed {
            self.restat(now);
            self.save()?;
        } else if self.restat(now) {
            // (only what's in some files: the index stays as it is)
            bump_rev();
            return Ok(true);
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
        let file = format!("{dir}/{}", dest.file_name().unwrap().to_string_lossy());
        self.forget(&file);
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
        let at = self.place(&place, &page);
        let mut item = Item::new(kind, file, at, w, self.next_z(), page);
        item.caption = place.caption.unwrap_or_default().trim().to_string();
        item.source = source;
        (item.iw, item.ih, item.seconds) = (size.map(|s| s.0), size.map(|s| s.1), seconds);
        self.index.items.push(item.clone());
        self.save()?;
        Ok(item)
    }

    pub fn add_text(&mut self, text: &str, place: Place) -> io::Result<Item> {
        let w = place.w.unwrap_or(Kind::Text.default_width()).max(20.0);
        let font = place.font.filter(|f| *f > 0.0).map(|f| f.clamp(6.0, 400.0));
        let place = self.settle(place, w, text_height(text, font.unwrap_or(28.0), w))?;
        let page = self.page_for(place.page.as_deref())?;
        let words: Vec<&str> = text.split_whitespace().take(6).collect();
        let stem = sanitize(&words.join("-").to_lowercase(), "note");
        let dest = unique_path(&self.root.join(TEXTS_DIR), &stem, "md");
        let file = format!("{TEXTS_DIR}/{}", dest.file_name().unwrap().to_string_lossy());
        self.forget(&file);
        fs::write(&dest, text)?;
        let at = self.place(&place, &page);
        let mut item = Item::new(Kind::Text, file, at, w, self.next_z(), page);
        item.font = font;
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
                let text = self.text_of(i);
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
                    // (whole numbers, unless that would leave the zone)
                    None => {
                        let whole = |v: f64, hi: f64| Some(v.round()).filter(|r| *r <= hi).unwrap_or(v);
                        return Some((whole(x, zx1 - w), whole(y, zy1 - h)));
                    }
                }
            }
        }
        None
    }

    fn place(&self, place: &Place, page: &str) -> (f64, f64) {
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
            let text = self.text_of(now);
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
                self.files.get_mut().unwrap().forget(&item.file);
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
        let text = self.text_of(&item);
        let place = self.settle(place, w, Item { w, ..item.clone() }.rough_height(&text))?;
        let page = self.page_without(&item, place.page.as_deref().ok_or_else(|| invalid("say which page to show it on"))?)?;
        if page == item.page {
            return Err(invalid("it's already on that page"));
        }
        let (x, y) = self.place(&place, &page);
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
            self.forget(&item.file);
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
            self.forget(&item.file);
        } else if !self.root.join(dir).join(&name).is_file() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "the item's file is missing"));
        } else if item.file != format!("{dir}/{name}") {
            // (the file that's there is the one looked at)
            item.file = format!("{dir}/{name}");
            return self.restore(item, None);
        } else if let Some(now) = other {
            // It stayed on another page, and may have been changed there since.
            if now.added != item.added {
                return Err(io::Error::new(io::ErrorKind::NotFound, "the item's file is missing"));
            }
            item = Item { id: item.id, page: item.page, x: item.x, y: item.y, w: item.w, z: item.z, font: item.font, ..now };
        }
        // (as everything else on the board: see `add_*` and `update`)
        let mut seen = HashSet::new();
        item.tags.retain(|t| self.index.tags.iter().any(|d| &d.id == t) && seen.insert(t.clone()));
        item.w = item.w.max(20.0);
        item.font = item.font.filter(|f| *f > 0.0).map(|f| f.clamp(6.0, 400.0));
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
        let Some(name) = tag_name(name) else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a tag needs a name"));
        };
        // (names are compared as they're kept: one that's cut short may be there already)
        if let Some(t) = self.index.tags.iter().find(|t| t.name.eq_ignore_ascii_case(&name)) {
            return Ok(t.clone());
        }
        // No colour given: the next one in the palette.
        let color = color.unwrap_or(TagColor::ALL[(self.index.tags.len() + 1) % TagColor::ALL.len()]);
        let tag = Tag { id: new_id(), name, color, skip: false };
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
        let name = name.and_then(tag_name);
        if let Some(n) = &name {
            if self.index.tags.iter().any(|t| t.id != id && t.name.eq_ignore_ascii_case(n)) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("there's a tag called \"{n}\" already")));
            }
        }
        let Some(tag) = self.index.tags.iter_mut().find(|t| t.id == id) else { return Ok(None) };
        if let Some(n) = name {
            tag.name = n;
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
    pub fn middle(item: &Item, text: &str) -> (f64, f64) {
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
            .filter(|i| zone.has(Board::middle(i, &self.text_of(i))))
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
        let name = name.trim_end().to_string();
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
        let (x, y) = self.place(place, &page);
        Ok((page, x, y))
    }

    /// A video that has no keyframes yet (the newest first): its file.
    /// (Other than those in `busy`.)
    /// Whether a video has no keyframes yet (`needs_frames` finds which).
    pub fn wants_frames(&self) -> bool {
        self.index.items.iter().any(|i| i.kind == Kind::Video && i.frames.is_none())
    }

    pub fn needs_frames(&self, busy: &std::collections::HashSet<String>) -> Option<String> {
        self.index.items.iter()
            .filter(|i| i.kind == Kind::Video && i.frames.is_none() && !busy.contains(&i.file) && self.root.join(&i.file).is_file())
            .max_by_key(|i| (i.added, i.id.clone()))
            .map(|i| i.file.clone())
    }

    /// Keep the keyframes taken from a video file, on every item showing it.
    /// The first one that isn't blank becomes the poster (in place of one a
    /// browser made). With none, a browser will make one.
    pub fn set_frames(&mut self, file: &str, taken: crate::frames::Taken) -> io::Result<()> {
        let poster = taken.frames.get(taken.poster).map(|f| f.file.clone());
        let mut any = false;
        for item in self.index.items.iter_mut().filter(|i| i.file == file) {
            item.frames = Some(taken.frames.clone());
            if poster.is_some() {
                if let Some(old) = item.poster.as_ref().filter(|p| p.starts_with(POSTERS_DIR)) {
                    let _ = fs::remove_file(self.root.join(old));
                }
                item.poster = poster.clone();
            }
            any = true;
        }
        if any { self.save()?; }
        Ok(())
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
pub fn sanitize(s: &str, fallback: &str) -> String {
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
        Some("md" | "txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Path for showing to the user (strips Windows' `\\?\` verbatim prefix).
pub fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or_else(|| s.into_owned())
}

/// What's in a board's images/, videos/ and texts/ folders: each file's
/// stamp, and the files in order. Made without the board (it takes a while
/// on a large one), then given to `Board::apply`.
pub struct Listing {
    now: HashMap<String, Stamp>,
    listed: Vec<(Kind, String)>,
}

impl Listing {
    pub fn of(root: &Path) -> Listing {
        let mut now: HashMap<String, Stamp> = HashMap::new();
        let mut listed = vec![];
        for kind in [Kind::Image, Kind::Video, Kind::Text] {
            let Ok(entries) = fs::read_dir(root.join(kind.dir())) else { continue };
            let mut names: Vec<(String, Stamp)> = entries.flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().unwrap_or_else(|n| n.to_string_lossy().into_owned());
                    let path = Path::new(&name);
                    if hidden(path) || !has_ext(path, kind.exts()) {
                        return None;
                    }
                    // (looked up from the folder: quicker than from the whole path; a link is followed)
                    let meta = match e.metadata() {
                        Ok(m) if m.file_type().is_symlink() => fs::metadata(e.path()),
                        m => m,
                    };
                    Some((name, Stamp::of(&meta.ok().filter(|m| m.is_file())?)))
                })
                .collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, stamp) in names {
                let rel = format!("{}/{name}", kind.dir());
                now.insert(rel.clone(), stamp);
                listed.push((kind, rel));
            }
        }
        Listing { now, listed }
    }
}

/// A tag's name as it's kept: trimmed, at most 40 characters (none if empty).
pub fn tag_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(40).collect();
    Some(name.trim_end().to_string()).filter(|n| !n.is_empty())
}

/// Summary of a board for the home screen, read without opening it.
#[derive(Clone)]
pub struct Peek {
    pub count: usize,
    pub previews: Vec<String>,
}

pub fn peek(dir: &Path) -> Option<Peek> {
    // (read again only when its index file changes: the home screen asks often)
    static KEPT: Mutex<Option<HashMap<PathBuf, (Stamp, Peek)>>> = Mutex::new(None);
    let stamp = Stamp::of(&fs::metadata(dir.join(INDEX_FILE)).ok()?);
    if let Some((s, p)) = KEPT.lock().unwrap().get_or_insert_with(HashMap::new).get(dir) {
        if *s == stamp {
            return Some(p.clone());
        }
    }
    let peek = read_peek(dir)?;
    KEPT.lock().unwrap().get_or_insert_with(HashMap::new).insert(dir.to_path_buf(), (stamp, peek.clone()));
    Some(peek)
}

fn read_peek(dir: &Path) -> Option<Peek> {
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
