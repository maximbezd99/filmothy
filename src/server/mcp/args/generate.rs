use crate::board::{ItemKey, edit::To};
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct GenerateImage {
    /// One for each image to make, made at the same time. Several takes of one idea: several entries.
    #[serde(default)]
    pub images: Vec<ImageAsked>,
    /// Or the sheet of this character (its number): its prompt and aspect ratio are used.
    pub character: Option<ItemKey>,
    /// Images to work from (to edit, restyle, combine, keep a character the same), by number, in order; at most 16.
    /// A prompt can say @Image1, @Image2… Not every model takes them.
    #[serde(default)]
    pub references: Vec<ItemKey>,
    /// Model id, from list_models. Default: the one used last.
    pub model: Option<String>,
    /// e.g. 16:9, one the model has. Default: the model's choice.
    pub aspect_ratio: Option<String>,
    /// Where: {page?, zone?} a free spot there; {x, y, page?}; {below: 412} or {right_of: 412} the first free spot beside an item; gap?: px between (24).
    /// Default: right of everything on the first page.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub to: To,
    #[schema(minimum = 1)]
    pub columns: Option<usize>,
    /// Width of each in canvas px (default 300).
    pub width: Option<f64>,
}

#[derive(Deserialize, ToSchema)]
pub struct ImageAsked {
    pub prompt: String,
    pub caption: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct GenerateVideo {
    /// What happens in it: subject, motion, camera, sound.
    pub prompt: String,
    pub caption: Option<String>,
    /// Model id, from list_models. Default: the one used last.
    pub model: Option<String>,
    /// Seconds. Default: 5, or the closest the model has.
    pub duration: Option<u32>,
    /// e.g. 720p (the default, if the model has it).
    pub resolution: Option<String>,
    /// e.g. 9:16. Default: the closest to the first frame, or 16:9.
    pub aspect_ratio: Option<String>,
    /// With sound (default true), for models where it's a choice.
    pub audio: Option<bool>,
    /// The image it starts from, by number.
    pub first_frame: Option<ItemKey>,
    /// The image it ends on (needs first_frame; not every model).
    pub last_frame: Option<ItemKey>,
    /// Images that guide it (a character, an object, a style) without being a frame of it, by number: @Image1, @Image2…
    /// in the prompt. Not together with first_frame.
    #[serde(default)]
    pub references: Vec<ItemKey>,
    /// Where: {page?, zone?} a free spot there; {x, y, page?}; {below: 412} or {right_of: 412} the first free spot beside an item; gap?: px between (24).
    /// Default: right of everything on the first page.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub to: To,
    /// Its width in canvas px (default 400).
    pub width: Option<f64>,
}

#[derive(Deserialize, ToSchema, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Image,
    Video,
}

#[derive(Deserialize, ToSchema)]
pub struct ListModels {
    pub kind: MediaKind,
    /// Only those with this in their name or id.
    pub find: Option<String>,
    /// Only those that take reference images.
    #[serde(default)]
    pub references: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct CheckGeneration {
    /// Generation ids. Default: all that are running.
    #[serde(default)]
    pub ids: Vec<String>,
    /// Wait up to this many seconds for them to finish (default 45).
    #[schema(maximum = 50)]
    pub wait: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct ListGenerations {
    /// Only those with this phrase in their prompt.
    pub text: Option<String>,
    /// How many, newest first (default 20).
    #[schema(minimum = 1, maximum = 200)]
    pub limit: Option<usize>,
    /// Prompts whole, not cut short.
    #[serde(default)]
    pub full: bool,
}
