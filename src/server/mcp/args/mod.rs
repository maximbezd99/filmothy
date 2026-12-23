//! What the tools take. The `///` here go into their `inputSchema`s: assistants read them.

mod character;
mod timeline;

pub use character::{CreateCharacter, SaveStyle, SearchAssets, UpdateCharacter};
pub use timeline::{CheckRender, CreateTimeline, EditTimeline, RenderTimeline, TimelineId, TimelineLevels, ViewTimeline};

use crate::board::{Place, Priority, TagColor};
use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema, Default)]
pub struct Nothing {}

/// Where a new item goes.
#[derive(Deserialize, ToSchema, Default)]
pub struct Pos {
    /// Left edge in canvas px. Omit (with y) to auto-place.
    pub x: Option<f64>,
    /// Top edge in canvas px.
    pub y: Option<f64>,
    /// Width in canvas px.
    pub width: Option<f64>,
    /// Page name (or id). New items: the page to add it to (default: the first page). update_item: move the item to this page.
    pub page: Option<String>,
    /// Put it in a free spot in this zone (the zone's tag, or its id), instead of giving x and y.
    pub zone: Option<String>,
}

impl Pos {
    pub fn place(self, font: Option<f64>, caption: Option<String>) -> Place {
        Place { x: self.x, y: self.y, w: self.width, font, caption, page: self.page, zone: self.zone }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct OpenBoard {
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct Name {
    /// Board name.
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct DeleteBoard {
    /// Board name.
    pub board: String,
}

#[derive(Deserialize, ToSchema)]
pub struct RenameBoard {
    /// Current board name.
    pub board: String,
    /// New name.
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct Id {
    pub id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct GetPage {
    /// Page name (or id). Default: the first page.
    pub page: Option<String>,
    /// Only the items with this tag (their own, or from a zone they're in).
    pub tag: Option<String>,
    /// Only the items with no tag, so outside every zone.
    #[serde(default)]
    pub untagged: bool,
    /// Every item, also those with a tag marked `skip`.
    #[serde(default)]
    pub all: bool,
    /// Include every text in full (default false).
    #[serde(default)]
    pub full_text: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct ViewImages {
    /// Image or video item ids to view.
    pub ids: Option<Vec<String>>,
    /// Without ids: only from this page.
    pub page: Option<String>,
    /// Without ids: only with this tag (their own, or from a zone they're in).
    pub tag: Option<String>,
    /// Max images to return (default 6). Also the most keyframes shown of a video.
    #[schema(minimum = 1, maximum = 20)]
    pub limit: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct SearchBoard {
    /// What to look for.
    pub query: String,
    /// How many of each, pictures and texts (default 10).
    #[schema(minimum = 1, maximum = 50)]
    pub limit: Option<u64>,
    /// Only items on this page (name or id).
    pub page: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct AddText {
    pub text: String,
    /// Font size in px (default 28).
    pub font_size: Option<f64>,
    #[serde(flatten)]
    pub at: Pos,
}

#[derive(Deserialize, ToSchema)]
pub struct AddFromUrl {
    pub url: String,
    pub caption: Option<String>,
    #[serde(flatten)]
    pub at: Pos,
}

#[derive(Deserialize, ToSchema)]
pub struct AddFromBase64 {
    /// The file, base64-encoded, or a data: URL.
    pub data: String,
    /// Name hint for the saved file.
    pub filename: Option<String>,
    pub caption: Option<String>,
    #[serde(flatten)]
    pub at: Pos,
}

#[derive(Deserialize, ToSchema)]
pub struct GenerateImage {
    /// What to generate.
    pub prompt: String,
    /// OpenRouter model id, e.g. google/gemini-3.1-flash-image. Defaults to the model the user used last. See list_image_models.
    pub model: Option<String>,
    /// e.g. 1:1, 4:3, 3:4, 16:9, 9:16. Defaults to the model's own choice.
    pub aspect_ratio: Option<String>,
    /// Reference images for the model to work from (edit, restyle, combine, keep a character consistent…), in order, up to 16. Each is the id of an image item on this board (any page); to use any other image, add it to the board first. The prompt can point at them as @Image1, @Image2… Only some models take references; others reject them with a message.
    #[serde(default)]
    #[schema(value_type = Vec<String>)]
    pub references: Vec<Value>,
    pub caption: Option<String>,
    #[serde(flatten)]
    pub at: Pos,
}

#[derive(Deserialize, ToSchema)]
pub struct ListImageModels {
    /// Only models with this in their name or id.
    pub search: Option<String>,
    /// Only models that take reference images.
    #[serde(default)]
    pub references: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct GenerateVideo {
    /// What happens in the video: subject, motion, camera, sound.
    pub prompt: String,
    /// Model id from list_video_models. Defaults to the one the user used last.
    pub model: Option<String>,
    /// Length in seconds. Default: 5, or the closest the model has.
    #[schema(value_type = Option<i64>)]
    pub duration: Option<f64>,
    /// e.g. 720p (the default, if the model has it), 1080p.
    pub resolution: Option<String>,
    /// e.g. 16:9, 9:16. Default: the closest to the first frame, or 16:9.
    pub aspect_ratio: Option<String>,
    /// With sound (default true), for models where it's optional.
    pub audio: Option<bool>,
    /// Id of an image item the video starts from.
    pub first_frame: Option<String>,
    /// Id of an image item the video ends on (needs first_frame; not every model).
    pub last_frame: Option<String>,
    /// Images that guide the video (keep a character, an object or a style) without being a frame of it, in order: ids of image items on the board (add an image to the board first to use it). Point at them in the prompt as @Image1, @Image2… Only for models whose `max_references` is above 0, and not together with first_frame/last_frame.
    #[serde(default)]
    #[schema(value_type = Vec<String>)]
    pub references: Vec<Value>,
    pub caption: Option<String>,
    #[serde(flatten)]
    pub at: Pos,
}

#[derive(Deserialize, ToSchema)]
pub struct CheckGeneration {
    /// Generation id, from generate_video or list_generations.
    pub id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct Dismiss {
    /// Generation id.
    pub id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateItem {
    pub id: String,
    /// New text (text items).
    pub text: Option<String>,
    /// Font size in px (text items).
    pub font_size: Option<f64>,
    /// Caption, or a timeline's name. Empty string removes it.
    pub caption: Option<String>,
    /// Stacking order; higher is on top.
    pub z: Option<i64>,
    /// Put the item on top of everything.
    #[serde(default)]
    pub bring_to_front: bool,
    /// disabled: stays on the board, but to be ignored.
    #[schema(value_type = Option<Priority>)]
    pub priority: Option<String>,
    /// Tag names, replacing the item's own tags (not its zone_tags). Tags that don't exist yet are created.
    pub tags: Option<Vec<String>>,
    #[serde(flatten)]
    pub at: Pos,
}

#[derive(Deserialize, ToSchema)]
pub struct ShowOnPage {
    /// Item id.
    pub id: String,
    /// Page name (or id) to show it on.
    pub page: String,
    /// Left edge in canvas px. Omit (with y) to auto-place.
    pub x: Option<f64>,
    /// Top edge in canvas px.
    pub y: Option<f64>,
    /// Width in canvas px (default: the same as the original).
    pub width: Option<f64>,
    /// Font size in px (text items; default: the same).
    pub font_size: Option<f64>,
    /// Put it in a free spot in this zone (the zone's tag, or its id), instead of giving x and y.
    pub zone: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateZone {
    /// The tag it gives, which is also the zone's name. Created if it doesn't exist yet.
    pub tag: String,
    /// Page name (or id). Default: the first page.
    pub page: Option<String>,
    /// Left edge in canvas px.
    pub x: f64,
    /// Top edge in canvas px.
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateZone {
    /// Zone id (from get_page).
    pub id: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// Another tag for it. (To rename a tag, use update_tag.)
    pub tag: Option<String>,
    /// Move everything in the zone along with it (default false).
    #[serde(default)]
    pub move_items: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateTag {
    /// Current tag name (or id).
    pub tag: String,
    /// New name.
    pub name: Option<String>,
    #[schema(value_type = Option<TagColor>)]
    pub color: Option<String>,
    pub skip: Option<bool>,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateTag {
    pub name: String,
    #[schema(value_type = Option<TagColor>)]
    pub color: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct CreatePage {
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct RenamePage {
    /// Current page name (or id).
    pub page: String,
    /// New name.
    pub name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct DeletePage {
    /// Page name (or id).
    pub page: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ListGenerations {
    /// How many to list (default 20).
    #[schema(minimum = 1, maximum = 500)]
    pub limit: Option<u64>,
    /// Show prompts in full (default false).
    #[serde(default)]
    pub full_prompts: bool,
}
