//! Characters: each is an item whose file says what was chosen for it from an asset pack, how it's
//! drawn, and what the user has to add. It comes to a prompt, to generate the character with.

mod choose;
mod prompt;
mod styles;

pub use choose::{Change, TraitInput, category};
pub use prompt::prompt;
pub use styles::{OwnStyle, StylePatch};

use super::names::{relative, unique_path};
use super::{Board, CHARACTER_SHAPE, CHARACTERS_DIR, Item, Kind, Place, sanitize};
use crate::error::{Error, ErrorKind, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs};
use utoipa::ToSchema;

/// What was chosen for a character.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Character {
    /// The asset pack it's made from, and that pack's version when it was last changed.
    pub pack: String,
    pub pack_version: u32,
    /// The id of one of the pack's styles, or of the board's own.
    #[serde(default = "first_style")]
    pub style: String,
    /// What the sheet shows: the id of one of the pack's formats.
    #[serde(default = "first_format")]
    pub format: String,
    /// What was chosen in each category (by its id); nothing: not in here.
    #[serde(default)]
    pub traits: BTreeMap<String, Trait>,
    /// What to add, about all of it, in the user's words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// An item chosen in a category.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Trait {
    /// The item's id in the pack.
    pub item: String,
    /// The colour's name, or `auto` (the model chooses). Missing: it can't be coloured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

fn first_style() -> String {
    "photorealism".into()
}

fn first_format() -> String {
    "portrait-and-body".into()
}

pub fn parse(text: &str) -> Result<Character> {
    serde_json::from_str(text).map_err(|e| Error::new(ErrorKind::Unreadable, format!("the character's file can't be read: {e}")))
}

fn pretty(c: &Character) -> String {
    serde_json::to_string_pretty(c).expect("a character can be written") + "\n"
}

impl Board {
    pub fn add_character(&mut self, name: &str, c: &Character, place: Place) -> Result<Item> {
        let w = place.w.unwrap_or(Kind::Character.default_width()).max(200.0);
        let place = self.resolve_place(place, w, w * CHARACTER_SHAPE)?;
        let page = self.page_for(place.page.as_deref())?;
        let name = name.trim();
        let dest = unique_path(&self.root.join(CHARACTERS_DIR), &sanitize(&name.to_lowercase(), "character"), "json");
        let file = relative(CHARACTERS_DIR, &dest);
        self.forget(&file);
        fs::write(&dest, pretty(c))?;
        let at = self.place(&place, &page);
        let mut item = self.new_item(Kind::Character, file, at, w, page);
        item.caption = name.chars().take(80).collect();
        self.push(item.clone());
        Ok(item)
    }

    pub fn character(&self, id: &str) -> Result<(Item, Character)> {
        let item = self.item(id).ok_or_else(|| Error::not_found(format!("there's no item \"{id}\"")))?;
        if item.kind != Kind::Character {
            return Err(Error::invalid(format!("item {id} is a {:?}, not a character", item.kind).to_lowercase()));
        }
        Ok((item.clone(), parse(&self.read_text(item))?))
    }

    pub fn keep_character(&mut self, item: &Item, c: &Character) -> Result<()> {
        let path = self.root.join(&item.file);
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, pretty(c))?;
        fs::rename(&tmp, &path)?;
        self.forget(&item.file);
        self.changed(&item.id);
        Ok(())
    }
}
