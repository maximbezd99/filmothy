//! What the REST API returns. Its OpenAPI description is made from these, `///` text included.

use crate::board::{Generation, Item, Page, Tag, Zone, character::{Character, OwnStyle}, timeline::Timeline};
use serde::Serialize;
use serde_json::value::RawValue;
use utoipa::ToSchema;

/// An item as returned by the API.
#[derive(Serialize, ToSchema)]
pub struct ItemOut {
    #[serde(flatten)]
    pub item: Item,
    /// Displayed height in canvas px (images and videos; text height depends on rendering).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<f64>,
    /// The text (text items only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The timeline (timeline items only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline: Option<TimelineOut>,
    /// Why a timeline's file can't be read (someone wrote something wrong in it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline_error: Option<String>,
    /// The character (character items only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<Character>,
    /// Why a character's file can't be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_error: Option<String>,
    /// Ids of the tags it gets from the zones it's in (besides its own, in `tags`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zone_tags: Vec<String>,
    /// URL of the item's file, relative to the server. For images and videos it ends in
    /// `?v=<version>`, which changes whenever the file does, so the file can
    /// be cached for good.
    pub url: String,
    /// In `GET /api/boards/{board}` (and `POST /api/boards`),
    /// generated items carry `generated: true` instead of the full
    /// `generation` record, to keep the board small. Get the record from
    /// `GET /api/boards/{board}/items/{id}` or `GET /api/boards/{board}/generations`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub generated: bool,
    /// Which generation made it, where `generated` is given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generation_id: Option<String>,
    /// Where else on the board this same thing is. Everything but the place,
    /// the size and the font size is shared between them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also_on: Vec<Placement>,
    /// Set if this item is a reference: where its original is now. (Once the
    /// original is deleted, the oldest reference becomes the original.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original: Option<Placement>,
}

/// A timeline, and how long it is.
#[derive(Serialize, ToSchema, Clone)]
pub struct TimelineOut {
    #[serde(flatten)]
    pub timeline: Timeline,
    /// To the end of its last clip, in seconds.
    pub duration: f64,
}

/// One of the places of something that's on several pages.
#[derive(Serialize, ToSchema)]
pub struct Placement {
    /// Id of the page.
    pub page: String,
    /// Id of the item there.
    pub id: String,
}

/// A board.
#[derive(Serialize, ToSchema)]
pub struct BoardOut<'a> {
    pub id: String,
    pub name: String,
    /// Board folder.
    pub path: String,
    /// Changes whenever anything changes on it; compare with `/api/sync`.
    pub rev: u64,
    /// Every item, or with `?since=` only the new and changed ones. Generated
    /// items carry `generated: true` instead of their `generation` record, and
    /// videos have no `frames` (both are in `GET /api/boards/{board}/items/{id}`).
    #[schema(value_type = Vec<ItemOut>)]
    pub items: Vec<&'a RawValue>,
    /// Only in answer to `?since=`: the ids of items that are gone. Without
    /// this, `items` is the whole board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<&'a str>>,
    /// Tags defined on this board.
    #[schema(value_type = Vec<Tag>)]
    pub tags: &'a [Tag],
    /// Zones: rectangles that give their tag to the items in them (see `zone_tags` on those).
    #[schema(value_type = Vec<Zone>)]
    pub zones: &'a [Zone],
    /// Styles of the user's own, for characters.
    #[schema(value_type = Vec<OwnStyle>)]
    pub styles: &'a [OwnStyle],
    /// The board's pages, in order (at least one). Each item has a `page` id.
    #[schema(value_type = Vec<Page>)]
    pub pages: &'a [Page],
    /// Images and videos being made, and failed ones not dismissed yet (each has its place in `job`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub jobs: Vec<JobOut>,
}

/// An image or video that's being made (or failed), shown on the board as a placeholder.
#[derive(Serialize, ToSchema)]
pub struct JobOut {
    #[serde(flatten)]
    pub generation: Generation,
    /// How far it is, in percent (not every provider says).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<u32>,
}

/// A removed item, with where its file went (to undo with `/api/boards/{board}/items/restore`).
#[derive(Serialize, ToSchema)]
pub struct DeletedOut {
    pub ok: bool,
    pub item: ItemOut,
    /// The file's place in the board's `.trash/` folder.
    pub trashed: Option<String>,
}

/// An item in the board's trash. `item` and `trashed` are what `/api/boards/{board}/items/restore` takes.
#[derive(Serialize, ToSchema)]
pub struct TrashedItem {
    /// As it was; its `url` is that of its file in the trash.
    pub item: ItemOut,
    /// The file's place in the board's `.trash/` folder.
    pub trashed: String,
    /// When it was deleted (Unix seconds).
    pub at: u64,
    /// When it will be erased (Unix seconds).
    pub until: u64,
}

/// A board in the library's trash.
#[derive(Serialize, ToSchema)]
pub struct TrashedBoard {
    pub id: String,
    pub name: String,
    /// Number of items.
    pub count: usize,
    /// Up to four image files (relative paths) for a thumbnail.
    pub previews: Vec<String>,
    /// When it was deleted (Unix seconds).
    pub at: u64,
    /// When it will be erased (Unix seconds).
    pub until: u64,
}

/// The board's generated images and videos.
#[derive(Serialize, ToSchema)]
pub struct GenerationsOut {
    /// Newest first.
    pub generations: Vec<GenerationOut>,
    /// Total cost of all generations, in US dollars.
    pub total_cost: f64,
    pub count: usize,
    pub failed: usize,
    /// Videos still being made.
    pub running: usize,
}

#[derive(Serialize, ToSchema)]
pub struct GenerationOut {
    #[serde(flatten)]
    pub generation: Generation,
    /// Whether the result is still on the board.
    pub on_board: bool,
    /// URL of the file (relative to the server), if it's still on the board.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// For a video: URL of a still from it, once there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub poster_url: Option<String>,
}

/// A board in the library.
#[derive(Serialize, ToSchema)]
pub struct BoardSummary {
    /// Never changes; every address that's about the board has it.
    pub id: String,
    /// Also its folder's name in the library.
    pub name: String,
    /// Board folder.
    pub path: String,
    /// Number of items.
    pub count: usize,
    /// Up to four image files (relative paths) for a thumbnail.
    pub previews: Vec<String>,
    /// When the user last opened it, or an assistant began to work on it (Unix seconds; 0 if never).
    pub opened: u64,
    /// The user has it open in the app now (`GET /api/screens` says more).
    pub open: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SyncOut {
    /// The board's revision; when it changes, get what's new with `GET /api/boards/{board}?since=`. Without a board, the library's.
    pub rev: u64,
    /// The board's name now. Left out if it's gone, or none was asked about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Version of the web UI; when it changes, open pages reload themselves.
    pub ui: String,
    /// The board is being made searchable (see `/api/boards/{board}/search` for how far it got).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub indexing: bool,
}

#[derive(Serialize, ToSchema)]
pub struct OkOut {
    pub ok: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorOut {
    pub error: String,
}

/// Some of a board's items.
#[derive(Serialize, ToSchema)]
pub struct ItemsOut {
    /// How many match, whether they're in `items` or not.
    pub total: usize,
    /// How many more there are with a tag that's to be skipped (see `all`).
    pub left_out: usize,
    pub items: Vec<ItemOut>,
}
