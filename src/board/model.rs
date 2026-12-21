//! What a board is made of: items, pages, tags and zones, as they're kept in
//! its index file.

use super::generation::Generation;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"];
pub const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov"];
pub const TEXT_EXTS: &[&str] = &["md", "txt"];
pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac"];
pub const TIMELINE_EXTS: &[&str] = &["json"];

/// How high an audio item is (it's as high however wide it is).
pub const AUDIO_HEIGHT: f64 = 88.0;
/// How high a timeline's tracks and controls are, under its picture.
pub const TIMELINE_PANEL: f64 = 190.0;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Image,
    Video,
    Text,
    /// Music, a voice, a sound.
    Audio,
    /// A video edit: clips of other items on tracks, shown as a preview (see `timeline`).
    Timeline,
}

impl Kind {
    /// The board's subfolder for this kind's files.
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Image => super::IMAGES_DIR,
            Kind::Video => super::VIDEOS_DIR,
            Kind::Text => super::TEXTS_DIR,
            Kind::Audio => super::AUDIO_DIR,
            Kind::Timeline => super::TIMELINES_DIR,
        }
    }

    /// The extensions of the files it can be.
    pub fn exts(self) -> &'static [&'static str] {
        match self {
            Kind::Image => IMAGE_EXTS,
            Kind::Video => VIDEO_EXTS,
            Kind::Text => TEXT_EXTS,
            Kind::Audio => AUDIO_EXTS,
            Kind::Timeline => TIMELINE_EXTS,
        }
    }

    /// How wide a new item is, unless asked otherwise.
    pub fn default_width(self) -> f64 {
        match self {
            Kind::Image => 300.0,
            Kind::Video => 400.0,
            Kind::Text => 320.0,
            Kind::Audio => 360.0,
            Kind::Timeline => 800.0,
        }
    }

    /// Kept as words, read into memory: texts, and timelines (JSON).
    pub fn is_words(self) -> bool {
        matches!(self, Kind::Text | Kind::Timeline)
    }
}

/// Something on the board: an image, a video, a piece of text, a sound, or a timeline.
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
    /// Length of a video or a sound, in seconds.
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
    pub frames: Option<Vec<Keyframe>>,
    /// A sound's loudness along it (0–255 each), to draw its waveform.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wave: Option<Vec<u8>>,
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

impl Item {
    /// A new item with nothing but its file, place and width.
    pub fn new(id: String, kind: Kind, file: String, (x, y): (f64, f64), w: f64, z: i64, page: String) -> Item {
        Item {
            id, kind, file, x, y, w, z, font: None, caption: String::new(), source: None, added: super::now(),
            iw: None, ih: None, seconds: None, poster: None, frames: None, wave: None, priority: Priority::Default, tags: vec![],
            generation: None, page,
        }
    }

    /// Displayed height, when it can be known without rendering (images, videos and sounds).
    pub fn height(&self) -> Option<f64> {
        match (self.kind, self.iw, self.ih) {
            (Kind::Image | Kind::Video, Some(iw), Some(ih)) if iw > 0 && ih > 0 => Some(self.w * ih as f64 / iw as f64),
            (Kind::Audio, ..) => Some(AUDIO_HEIGHT),
            _ => None,
        }
    }

    /// Its height, guessed where only a browser knows it exactly (`text`: what
    /// a text or a timeline's file says). The page guesses the same way: see
    /// `roughHeight` in the page's code.
    pub fn rough_height(&self, text: &str) -> f64 {
        match self.kind {
            Kind::Text => text_height(text, self.font.unwrap_or(28.0), self.w),
            Kind::Timeline => {
                let (w, h) = super::timeline::shape_of(text);
                self.w * h / w + TIMELINE_PANEL
            }
            _ => self.height().unwrap_or(self.w),
        }
    }

    /// Where it counts as being (`text`: of a text item): its middle.
    pub fn middle(&self, text: &str) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.rough_height(text) / 2.0)
    }
}

/// How high a text is about, in a font of `font` px in a box `w` wide: as the
/// page guesses it (a last line break makes no line of its own; a line's
/// length is counted in UTF-16 units, as JavaScript does).
pub fn text_height(text: &str, font: f64, w: f64) -> f64 {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: f64 = text.split('\n').map(|l| (l.encode_utf16().count() as f64 * font * 0.5 / w).ceil().max(1.0)).sum();
    lines * font * 1.2 + 4.0
}

/// Of the ids `others`, the one made first, if that was before `id` (ids grow with time).
pub fn oldest_id<'a>(id: &str, others: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let age = |i: &str| (i.len(), i.to_string());
    others.min_by_key(|i| age(i)).filter(|i| age(i) < age(id))
}

pub const DEFAULT_PAGE_ID: &str = "default";

pub fn default_page_id() -> String {
    DEFAULT_PAGE_ID.to_string()
}

/// A page of a board. Every board has at least one; new boards start with "Default".
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Page {
    pub id: String,
    pub name: String,
}

impl Page {
    pub fn default_page() -> Page {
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

/// A still the server took from a video.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Keyframe {
    /// When in the video, in seconds.
    pub t: f64,
    /// The JPEG, relative to the board folder.
    pub file: String,
}

/// The board's index file (`moodboard.json`).
#[derive(Serialize, Deserialize, Debug, PartialEq)]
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
    /// (`keyframes::VERSION`): older ones are taken again.
    #[serde(default)]
    pub frames_version: u32,
}

fn one() -> u32 {
    1
}

/// Changes to an item. Only the fields given are changed.
#[derive(Deserialize, Default, Clone, Debug, ToSchema)]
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

/// Changes to a zone. Only the fields given are changed.
#[derive(Deserialize, Default, Clone, Debug, ToSchema)]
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

/// Placement and options for a new item. Leave out x/y to place it to the
/// right of existing content.
#[derive(Deserialize, Default, Clone, Debug, ToSchema)]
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

/// An item that was removed, and where its file went.
pub struct Deleted {
    pub item: Item,
    /// The file's new place in `.trash/`, relative to the board folder.
    pub trashed: Option<String>,
}
