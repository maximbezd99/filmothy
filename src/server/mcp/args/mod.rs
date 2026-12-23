//! What the tools take. The `///` here go into their `inputSchema`s: assistants read them.

mod character;
mod edit;
mod generate;
mod timeline;

pub use character::{CreateCharacter, GetCharacter, SaveStyle, SearchAssets, UpdateCharacter};
pub use edit::EditBoard;
pub use generate::{CheckGeneration, GenerateImage, GenerateVideo, ImageAsked, ListGenerations, ListModels, MediaKind};
pub use timeline::{CheckRender, CreateTimeline, EditTimeline, RenderTimeline, TimelineId, TimelineLevels, ViewTimeline};

use crate::board::{ItemKey, Kind, Pick, edit::To};
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema, Default)]
pub struct Nothing {}

/// What the tools that are about a board take besides their own.
#[derive(Deserialize, ToSchema)]
pub struct OnBoard {
    pub board: String,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateBoard {
    /// The new board's name.
    pub name: String,
    /// The pages it starts with (default: one, called Default).
    #[serde(default)]
    pub pages: Vec<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct RenameBoard {
    pub new_name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct GetBoard {
    /// Only pages and tags with this in their name, on a board with very many.
    pub find: Option<String>,
    /// A revision (`rev`): also say everything others changed since.
    pub since: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct GetItems {
    /// These items, by number: everything about each (full text, tags, how it was generated, file). Not with the filters.
    pub items: Option<Vec<ItemKey>>,
    #[serde(flatten)]
    pub which: Pick,
    /// Texts whole, not cut short.
    #[serde(default)]
    pub full: bool,
    /// The last added first, instead of in reading order.
    #[serde(default)]
    pub newest: bool,
    /// Go on from this place in the list, as the last reply says. 1 lists a large page from its start, instead of its outline.
    #[schema(minimum = 1)]
    pub from: Option<usize>,
    /// Look in the trash instead: what was deleted in the last 7 days.
    #[serde(default)]
    pub trash: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct SearchBoard {
    /// Words that are written on it, or what it shows or is about.
    pub query: String,
    /// Only on this page.
    pub page: Option<String>,
    /// Only this kind.
    pub kind: Option<Kind>,
    /// Only with this tag (their own, or from a zone they're in).
    pub tag: Option<String>,
    /// How many to list (default 15).
    #[schema(minimum = 1, maximum = 100)]
    pub limit: Option<usize>,
}

#[derive(Deserialize, ToSchema)]
pub struct ViewImages {
    /// By number.
    pub items: Option<Vec<ItemKey>>,
    #[serde(flatten)]
    pub which: Pick,
    /// For one video: how it looks at these seconds, instead of at its keyframes.
    pub times: Option<Vec<f64>>,
    /// How many on the sheet (default 20): fewer are larger.
    #[schema(minimum = 1, maximum = 48)]
    pub limit: Option<usize>,
    /// Go on from this place in the list.
    #[schema(minimum = 1)]
    pub from: Option<usize>,
}

#[derive(Deserialize, ToSchema)]
pub struct ViewPage {
    /// Page name (default: the page the user is on, or the first).
    pub page: Option<String>,
    /// Only this part: x, y, width, height.
    #[schema(value_type = Option<Vec<f64>>)]
    pub within: Option<[f64; 4]>,
}

#[derive(Deserialize, ToSchema)]
pub struct AddMedia {
    pub files: Vec<MediaFile>,
    /// Where: {page?, zone?} a free spot there; {x, y, page?}; {below: 412} or {right_of: 412} the first free spot beside an item; gap?: px between (24).
    /// Default: right of everything on the first page.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub to: To,
    /// How many in a row (default: about as many as there are rows).
    #[schema(minimum = 1)]
    pub columns: Option<usize>,
    /// Width of each in canvas px (default: images 300, videos 400, sounds 360).
    pub width: Option<f64>,
}

#[derive(Deserialize, ToSchema)]
pub struct MediaFile {
    /// A link (to the file, or to a web page: its preview image is used), a file's whole path on the machine Filmothy runs on, or a data: URL.
    pub src: String,
    pub caption: Option<String>,
}
