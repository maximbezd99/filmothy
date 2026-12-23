//! What can't go together is taken off: what was chosen last stays.

use super::{Character, Trait, first_format, first_style};
use crate::error::{Error, Result};
use crate::packs::{Asset, Category, Pack};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use utoipa::ToSchema;

/// How likely a category that can be empty is to be, at random.
const NOTHING: f64 = 0.55;

/// What to choose in a category: an item's id, or the item with its colour.
#[derive(Deserialize, Clone, Debug, ToSchema)]
#[serde(untagged, expecting = "a trait is a feature's id, or {item, color}")]
pub enum TraitInput {
    Id(String),
    Full(TraitChoice),
}

#[derive(Deserialize, Clone, Debug, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TraitChoice {
    /// The item's id. Left out: the one chosen now (to change its colour).
    pub item: Option<String>,
    /// A colour of the pack, or `auto` to let the model choose. Left out: as in the item's
    /// picture (or as it was, if it was changed before).
    pub color: Option<String>,
}

/// Made in this order.
#[derive(Default)]
pub struct Change {
    /// An id.
    pub style: Option<String>,
    pub format: Option<String>,
    pub note: Option<String>,
    pub clear: bool,
    /// Give every category that needs one its first item.
    pub defaults: bool,
    /// Choose everything at random, with these numbers in 0..1.
    pub random: Option<Box<dyn FnMut() -> f64 + Send>>,
    pub traits: BTreeMap<String, Option<TraitInput>>,
}

impl Character {
    pub fn new(pack: &Pack) -> Character {
        Character {
            pack: pack.id.clone(), pack_version: pack.version, style: first_style(), format: first_format(), traits: BTreeMap::new(), note: String::new(),
        }
    }

    /// -> what was taken off because it can't go with what was chosen.
    pub fn change(&mut self, pack: &Pack, mut change: Change) -> Result<Vec<String>> {
        self.pack_version = pack.version;
        if let Some(style) = change.style {
            self.style = style;
        }
        if let Some(format) = change.format {
            if pack.format(&format).is_none() {
                let all: Vec<&str> = pack.formats.iter().map(|f| f.id.as_str()).collect();
                return Err(Error::invalid(format!("there's no format \"{format}\" (formats: {})", all.join(", "))));
            }
            self.format = format;
        }
        if let Some(note) = &change.note {
            self.note = note.trim().to_string();
        }
        if change.clear || change.random.is_some() {
            self.traits.clear();
        }
        if change.defaults {
            for c in pack.categories.iter().filter(|c| c.always) {
                self.traits.insert(c.id.clone(), chosen(&c.items[0]));
            }
        }
        if let Some(random) = &mut change.random {
            for c in &pack.categories {
                if let Some(item) = any_of(c, random) {
                    self.traits.insert(c.id.clone(), chosen(item));
                    self.take_off(pack, c);
                }
            }
        }
        for id in change.traits.keys() {
            category(pack, id)?;
        }
        let mut off = vec![];
        for c in &pack.categories {
            let Some(input) = change.traits.remove(&c.id) else { continue };
            match input {
                None => { self.traits.remove(&c.id); }
                Some(input) => {
                    let t = self.resolve(pack, c, input)?;
                    let new = self.traits.get(&c.id).is_none_or(|old| old.item != t.item);
                    self.traits.insert(c.id.clone(), t);
                    if new {
                        off.extend(self.take_off(pack, c));
                    }
                }
            }
        }
        Ok(off)
    }

    fn resolve(&self, pack: &Pack, c: &Category, input: TraitInput) -> Result<Trait> {
        let (item, color) = match input {
            TraitInput::Id(i) => (Some(i), None),
            TraitInput::Full(TraitChoice { item, color }) => (item, color),
        };
        let old = self.traits.get(&c.id);
        let id = item.or_else(|| old.map(|t| t.item.clone()))
            .ok_or_else(|| Error::invalid(format!("say which item to choose in \"{}\"", c.id)))?;
        let item = c.item(&id)
            .ok_or_else(|| Error::invalid(format!("there's no \"{id}\" in {} (see its items in the asset pack)", c.id)))?;
        let mut t = chosen(item);
        if let Some(color) = color {
            if color != "auto" && !pack.colors.iter().any(|c| c.name == color) {
                let all: Vec<&str> = pack.colors.iter().map(|c| c.name.as_str()).collect();
                return Err(Error::invalid(format!("there's no colour \"{color}\" (auto, {})", all.join(", "))));
            }
            if item.color.is_none() {
                return Err(Error::invalid(format!("{} ({id}) can't be given a colour", item.label)));
            }
            t.color = Some(color);
        } else if let (Some(old), true) = (old, item.color.is_some()) {
            // A colour of the user's own stays with the category.
            let was = c.item(&old.item).and_then(|i| i.color.as_ref());
            if was.is_some_and(|d| old.color.as_ref() != Some(&d.default)) {
                t.color = old.color.clone();
            }
        }
        Ok(t)
    }

    fn take_off(&mut self, pack: &Pack, winner: &Category) -> Vec<String> {
        let rules_out = |id: &str, traits: &BTreeMap<String, Trait>| -> BTreeSet<String> {
            let item = traits.get(id).and_then(|t| pack.category(id)?.item(&t.item));
            item.map(|i| i.conflicts.iter().filter(|c| *c != id).cloned().collect()).unwrap_or_default()
        };
        let mut off = rules_out(&winner.id, &self.traits);
        off.extend(self.traits.keys().filter(|k| **k != winner.id && rules_out(k, &self.traits).contains(&winner.id)).cloned());
        off.into_iter().filter_map(|id| {
            let t = self.traits.remove(&id)?;
            let c = pack.category(&id)?;
            let label = c.item(&t.item).map_or(t.item.as_str(), |i| i.label.as_str());
            Some(format!("took off {label} ({}): it can't go with what's chosen in {}", c.label, winner.label))
        }).collect()
    }
}

pub fn category<'a>(pack: &'a Pack, id: &str) -> Result<&'a Category> {
    pack.category(id).ok_or_else(|| {
        let all: Vec<&str> = pack.categories.iter().map(|c| c.id.as_str()).collect();
        Error::invalid(format!("there's no category \"{id}\" (categories: {})", all.join(", ")))
    })
}

fn chosen(item: &Asset) -> Trait {
    Trait { item: item.id.clone(), color: item.color.as_ref().map(|c| c.default.clone()) }
}

fn any_of<'a>(c: &'a Category, random: &mut dyn FnMut() -> f64) -> Option<&'a Asset> {
    if !c.always && random() < NOTHING {
        return None;
    }
    c.items.get((random() * c.items.len() as f64) as usize)
}
