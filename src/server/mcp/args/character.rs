use crate::board::character::TraitInput;
use serde::Deserialize;
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct SearchAssets {
    /// Words to look for in names, ids and descriptions, e.g. "leather jacket" (all of them have to be there).
    pub query: Option<String>,
    /// Only this category (its id, e.g. `hairstyle`), or group of categories (e.g. `clothing`).
    pub category: Option<String>,
    /// Also return pictures of the first 12.
    #[serde(default)]
    pub thumbnails: bool,
    /// At most this many (default 40).
    pub limit: Option<usize>,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateCharacter {
    /// What it's called (shown on the board).
    pub name: Option<String>,
    /// How it's drawn: `photorealism` (default), `anime`, or the name of one of the user's own styles.
    pub style: Option<String>,
    /// What the sheet shows (default `portrait-and-body`), e.g. `turnaround`; search_assets lists them.
    pub format: Option<String>,
    /// What the features don't say, in words; added to the prompt, e.g. "sleeves rolled up, a scar over the left eyebrow".
    pub note: Option<String>,
    /// For each category id: a feature's id, or {item, color?}. color: a colour name or `auto`.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub traits: BTreeMap<String, Option<TraitInput>>,
    /// Choose everything that isn't in `traits` at random.
    #[serde(default)]
    pub random: bool,
    /// Page name (or id) to put it on (default: the first page).
    pub page: Option<String>,
    /// Left edge on the board, in canvas px. Omit (with y) to auto-place.
    pub x: Option<f64>,
    /// Top edge on the board.
    pub y: Option<f64>,
    /// Put it in a free spot in this zone (its tag, or its id).
    pub zone: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct UpdateCharacter {
    /// The character's item id.
    pub id: String,
    /// `photorealism`, `anime`, or the name of one of the user's own styles.
    pub style: Option<String>,
    /// What the sheet shows, e.g. `turnaround`.
    pub format: Option<String>,
    /// What the features don't say, in words (replaces what was there; empty: nothing).
    pub note: Option<String>,
    /// For each category id to change: a feature's id, or {item?, color?}, or null to take it off.
    #[serde(default)]
    #[schema(value_type = Object)]
    pub traits: BTreeMap<String, Option<TraitInput>>,
    /// Take off everything first.
    #[serde(default)]
    pub clear: bool,
    /// Choose everything at random first.
    #[serde(default)]
    pub random: bool,
}

#[derive(Deserialize, ToSchema)]
pub struct SaveStyle {
    /// The name (or id) of the user's own style to change. Omit to make a new one.
    pub style: Option<String>,
    /// Its name, or its new one. A new style needs it.
    pub name: Option<String>,
    /// What it looks like, in words, e.g. "loose ink lines on rough paper, muted watercolour". A new style needs it.
    pub description: Option<String>,
}
