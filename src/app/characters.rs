use super::AppState;
use super::views::{files_url, item_value};
use crate::board::character::{Change, Character, Style, TraitInput, prompt};
use crate::board::{Board, Item, Place};
use crate::error::{Error, Result};
use crate::packs::{Pack, thumb_url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use utoipa::ToSchema;

/// The reference sheet's shape.
const ASPECT: &str = "16:9";

/// A new character.
#[derive(Deserialize, ToSchema, Default)]
pub struct NewCharacter {
    /// What it's called (shown under it).
    pub name: Option<String>,
    #[serde(flatten)]
    pub choices: CharacterPatch,
    /// Don't give the basics (gender, age, hairstyle, clothes…) that aren't in `traits` a default.
    #[serde(default)]
    pub bare: bool,
    #[serde(flatten)]
    pub place: Place,
}

/// Changes to a character: only what's given changes.
#[derive(Deserialize, ToSchema, Default)]
pub struct CharacterPatch {
    pub style: Option<Style>,
    /// What to add to the prompt, about the whole character, e.g. "a scar over the left eyebrow,
    /// wet hair". Empty: nothing. It stays when the features are cleared or chosen at random.
    pub note: Option<String>,
    /// For each category (by id): the id of the item to choose, or `{item, color}`, or
    /// null for nothing. The categories and items are in the pack (`GET /api/packs/{id}`).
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

impl CharacterPatch {
    fn change(self) -> Change {
        let random = self.random.then(|| Box::new(dice) as _);
        Change { style: self.style, note: self.note, clear: self.clear, defaults: false, random, traits: self.traits }
    }
}

fn dice() -> f64 {
    let n = getrandom::u32().unwrap_or(0);
    n as f64 / (u32::MAX as f64 + 1.0)
}

/// A character, and what it comes to.
#[derive(Serialize, ToSchema)]
pub struct CharacterView {
    /// The item on the board.
    pub id: String,
    pub name: String,
    pub character: Character,
    /// What's chosen, in words.
    pub said: Vec<TraitSaid>,
    /// Traits taken off by this change, because they can't go with what was chosen.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub did: Vec<String>,
    /// Chosen items the pack doesn't have any more (left out of the prompt).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// What to generate it with.
    pub prompt: String,
    /// The shape to generate it in.
    pub aspect_ratio: String,
    /// The character's file.
    pub url: String,
}

#[derive(Serialize, ToSchema)]
pub struct TraitSaid {
    pub category: String,
    pub item: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// A picture of the item (a visual reference; relative to the server).
    pub image: String,
}

fn view(pack: &Pack, item: &Item, c: Character, did: Vec<String>) -> CharacterView {
    let said: Vec<TraitSaid> = pack.categories.iter().filter_map(|cat| {
        let t = c.traits.get(&cat.id)?;
        let i = cat.item(&t.item)?;
        Some(TraitSaid { category: cat.id.clone(), item: i.id.clone(), label: i.label.clone(), color: t.color.clone(), image: thumb_url(pack, &i.id) })
    }).collect();
    let missing = c.traits.iter().filter(|(k, _)| !said.iter().any(|s| s.category == **k)).map(|(k, t)| format!("{k}: {}", t.item)).collect();
    CharacterView {
        id: item.id.clone(), name: item.caption.clone(), prompt: prompt(pack, &c), aspect_ratio: ASPECT.into(),
        url: files_url(&item.file), character: c, said, did, missing,
    }
}

impl AppState {
    pub fn pack(&self, id: &str) -> Result<&Pack> {
        self.packs.get(id).ok_or_else(|| Error::not_found(format!("there's no asset pack \"{id}\"")))
    }

    pub fn asset_thumb(&self, pack: &str, item: &str) -> Result<&'static [u8]> {
        self.packs.thumb(pack, item).ok_or_else(|| Error::not_found("no such picture"))
    }

    pub async fn create_character(&self, b: NewCharacter) -> Result<Value> {
        let pack = self.packs.first();
        let mut c = Character::new(pack);
        let change = Change { defaults: !b.bare && !b.choices.random, ..b.choices.change() };
        c.change(pack, change)?;
        let name = b.name.unwrap_or_else(|| "Character".into());
        self.write(|board| {
            let item = board.add_character(&name, &c, b.place)?;
            Ok(item_value(board, &item))
        }).await
    }

    pub async fn character_view(&self, id: &str) -> Result<CharacterView> {
        let (item, c) = self.read(|b: &Board| b.character(id)).await?;
        Ok(view(self.pack(&c.pack)?, &item, c, vec![]))
    }

    pub async fn update_character(&self, id: &str, patch: CharacterPatch) -> Result<CharacterView> {
        let change = patch.change();
        self.write(|b| {
            let (item, mut c) = b.character(id)?;
            let pack = self.pack(&c.pack)?;
            let did = c.change(pack, change)?;
            b.keep_character(&item, &c)?;
            Ok(view(pack, &item, c, did))
        }).await
    }
}
