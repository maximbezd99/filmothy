//! Asset packs: catalogues of things to choose from, each with the words a prompt says it in and a
//! picture, and the styles and formats to draw what's chosen in. They're built into the app from `packs/<id>/`: `pack.json`, and `thumbs/<item>.webp`,
//! 256 px wide. After changing one, raise its `version`: browsers keep pictures by it.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

type BuiltIn = (&'static str, &'static [(&'static str, &'static [u8])]);

include!(concat!(env!("OUT_DIR"), "/packs.rs"));

/// A catalogue of assets.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub version: u32,
    /// The first is a new character's.
    pub styles: Vec<Style>,
    /// The first is a new character's.
    pub formats: Vec<Format>,
    /// The colours items can be given.
    pub colors: Vec<Swatch>,
    /// Categories that belong together, in order.
    pub groups: Vec<Named>,
    /// In the order a prompt says them.
    pub categories: Vec<Category>,
}

/// A way of drawing: it changes nothing about who is drawn.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct Style {
    pub id: String,
    pub label: String,
    pub description: String,
    pub look: Look,
}

/// A style, in words for the prompt.
#[derive(Serialize, Deserialize, Clone, ToSchema)]
pub struct Look {
    pub rendering: Rendering,
    /// How to read what was chosen.
    pub interpretation: String,
    pub exclusions: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, ToSchema)]
pub struct Rendering {
    pub medium: String,
    pub materials: String,
    pub lighting: String,
    pub background: String,
    pub camera: String,
}

/// What a sheet shows of a character, and where.
#[derive(Serialize, Deserialize, ToSchema)]
pub struct Format {
    pub id: String,
    pub label: String,
    pub description: String,
    /// The shape to generate it in, e.g. `16:9`.
    pub aspect_ratio: String,
    /// The whole of it, in words for the prompt.
    pub canvas: String,
    /// What's between the views, in words for the prompt. Missing: there's one view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    pub views: Vec<SheetView>,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct SheetView {
    /// Its name in the prompt.
    pub id: String,
    pub figure: Figure,
    /// Left, top, width and height, as parts of the sheet's.
    pub at: [f64; 4],
    /// What it shows, in words for the prompt.
    pub framing: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Figure {
    /// Head and shoulders.
    Portrait,
    /// Head and shoulders, for the expression.
    Face,
    /// From head to toe.
    Front,
    Side,
    Back,
}

impl Figure {
    pub fn is_whole(self) -> bool {
        matches!(self, Figure::Front | Figure::Side | Figure::Back)
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Swatch {
    /// What a prompt says.
    pub name: String,
    /// `#rrggbb`, only for showing it.
    pub hex: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Named {
    pub id: String,
    pub label: String,
}

/// What one item is chosen from (hairstyle, shoes…).
#[derive(Serialize, Deserialize, ToSchema)]
pub struct Category {
    pub id: String,
    pub label: String,
    /// The group it's in.
    pub group: String,
    /// Everyone has one: a new character starts with its first item.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub always: bool,
    /// Items are held: which hand, in words for the prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holds: Option<String>,
    pub items: Vec<Asset>,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct Asset {
    pub id: String,
    pub label: String,
    /// What a prompt says.
    pub prompt: String,
    /// Set if its colour can be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<AssetColor>,
    /// Categories that can't have anything while it's chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<String>,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct AssetColor {
    /// The colour in its picture (or `auto`).
    pub default: String,
    /// The part that's coloured, in words for the prompt.
    pub target: String,
}

impl Pack {
    pub fn style(&self, id: &str) -> Option<&Style> {
        self.styles.iter().find(|s| s.id == id)
    }

    pub fn format(&self, id: &str) -> Option<&Format> {
        self.formats.iter().find(|f| f.id == id)
    }

    pub fn category(&self, id: &str) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }
}

impl Category {
    pub fn item(&self, id: &str) -> Option<&Asset> {
        self.items.iter().find(|i| i.id == id)
    }
}

pub struct Packs {
    packs: Vec<Pack>,
}

impl Default for Packs {
    fn default() -> Packs {
        Packs { packs: BUILT_IN.iter().map(|(json, _)| serde_json::from_str(json).expect("a built-in pack can be read")).collect() }
    }
}

impl Packs {
    pub fn all(&self) -> &[Pack] {
        &self.packs
    }

    pub fn get(&self, id: &str) -> Option<&Pack> {
        self.packs.iter().find(|p| p.id == id)
    }

    /// The pack new characters are made from.
    pub fn first(&self) -> &Pack {
        &self.packs[0]
    }

    pub fn thumb(&self, pack: &str, item: &str) -> Option<&'static [u8]> {
        self.packs.iter().zip(BUILT_IN).find(|(p, _)| p.id == pack)
            .and_then(|(_, (_, thumbs))| thumbs.iter().find(|(id, _)| *id == item))
            .map(|(_, bytes)| *bytes)
    }
}

pub fn thumb_url(pack: &Pack, item: &str) -> String {
    format!("/api/packs/{}/thumbs/{item}?v={}", pack.id, pack.version)
}
