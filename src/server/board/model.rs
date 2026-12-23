use super::{ItemKey, character::OwnStyle, generation::Generation};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"];
pub const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov"];
pub const TEXT_EXTS: &[&str] = &["md", "txt"];
pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac"];
pub const TIMELINE_EXTS: &[&str] = &["json"];
pub const CHARACTER_EXTS: &[&str] = &["json"];

// The same as the page's.
pub const AUDIO_HEIGHT: f64 = 88.0;
pub const TIMELINE_PANEL: f64 = 190.0;
/// A character's height, for its width.
pub const CHARACTER_SHAPE: f64 = 0.8;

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
    /// A character put together from an asset pack (see `character`).
    Character,
}

impl Kind {
    pub fn dir(self) -> &'static str {
        match self {
            Kind::Image => super::IMAGES_DIR,
            Kind::Video => super::VIDEOS_DIR,
            Kind::Text => super::TEXTS_DIR,
            Kind::Audio => super::AUDIO_DIR,
            Kind::Timeline => super::TIMELINES_DIR,
            Kind::Character => super::CHARACTERS_DIR,
        }
    }

    pub fn exts(self) -> &'static [&'static str] {
        match self {
            Kind::Image => IMAGE_EXTS,
            Kind::Video => VIDEO_EXTS,
            Kind::Text => TEXT_EXTS,
            Kind::Audio => AUDIO_EXTS,
            Kind::Timeline => TIMELINE_EXTS,
            Kind::Character => CHARACTER_EXTS,
        }
    }

    pub fn default_width(self) -> f64 {
        match self {
            Kind::Image => 300.0,
            Kind::Video => 400.0,
            Kind::Text => 320.0,
            Kind::Audio => 360.0,
            Kind::Timeline => 800.0,
            Kind::Character => 420.0,
        }
    }

    pub fn is_words(self) -> bool {
        matches!(self, Kind::Text | Kind::Timeline | Kind::Character)
    }
}

/// Something on the board: an image, a video, a piece of text, a sound, a timeline, or a character.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Item {
    pub id: String,
    /// Its number on this board, never given to another: what people and assistants call it by (`#412`).
    #[serde(default)]
    pub n: u32,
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
    /// (`GET /api/boards/{board}` leaves out all but empty lists.)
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
    pub fn height(&self) -> Option<f64> {
        match (self.kind, self.iw, self.ih) {
            (Kind::Image | Kind::Video, Some(iw), Some(ih)) if iw > 0 && ih > 0 => Some(self.w * ih as f64 / iw as f64),
            (Kind::Audio, ..) => Some(AUDIO_HEIGHT),
            (Kind::Character, ..) => Some(self.w * CHARACTER_SHAPE),
            _ => None,
        }
    }

    /// Guessed where only a browser knows it, as the page does (`roughHeight`).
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

    pub fn middle(&self, text: &str) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.rough_height(text) / 2.0)
    }
}

/// As the page guesses it: JavaScript counts a line's length in UTF-16 units.
pub fn text_height(text: &str, font: f64, w: f64) -> f64 {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: f64 = text.split('\n').map(|l| (l.encode_utf16().count() as f64 * font * 0.5 / w).ceil().max(1.0)).sum();
    lines * font * 1.2 + 4.0
}

/// The oldest of `others`, if it's older than `id`: ids grow with time.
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
    // Older boards may still have "prioritized" items.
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

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Index {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub items: Vec<Item>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<Zone>,
    /// The user's own, for characters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub styles: Vec<OwnStyle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub generations: Vec<Generation>,
    /// Never empty.
    #[serde(default)]
    pub pages: Vec<Page>,
    /// The `keyframes::VERSION` its keyframes were chosen with.
    #[serde(default)]
    pub frames_version: u32,
    /// The highest number given to an item so far.
    #[serde(default)]
    pub last_n: u32,
}

fn one() -> u32 {
    1
}

/// Changes to an item. Only the fields given are changed.
#[derive(Deserialize, Default, Clone, Debug, PartialEq, ToSchema)]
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
    /// Caption, or a timeline's name. Empty string removes it.
    pub caption: Option<String>,
    /// New text (text items).
    pub text: Option<String>,
    pub priority: Option<Priority>,
    /// Its tags from now on, by id or name.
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
    /// Move just these items along with it (ids or numbers), whatever else is in it.
    pub items: Option<Vec<ItemKey>>,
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
    /// Caption, or a timeline's name.
    pub caption: Option<String>,
    /// Page to add it to (id or name). Default: the first page.
    pub page: Option<String>,
    /// Put it in a free spot in this zone (its tag's name, or a zone's id), instead of giving x and y.
    pub zone: Option<String>,
    /// Put it in the first free spot below this item (id or number), instead of giving x and y.
    pub below: Option<ItemKey>,
    /// The same, to the right of this item.
    pub right_of: Option<ItemKey>,
    /// How far from that item, in px (default 24).
    pub gap: Option<f64>,
}

pub struct Deleted {
    pub item: Item,
    /// Its file's path in `.trash/`, if it was moved there.
    pub trashed: Option<String>,
}
