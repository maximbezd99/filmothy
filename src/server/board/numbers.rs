//! Every item has a number on its board, for people and assistants to call it by: short to say, to
//! read and to type, where an id is 20 characters.

use super::{Board, Item, Map, past::called};
use crate::error::{Error, Result};
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;
use utoipa::{PartialSchema, ToSchema, openapi::{ObjectBuilder, RefOr, Schema, Type, schema::SchemaType}};

/// An item, as it's said: by its number (`412`, `"#412"`) or its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemKey(pub String);

impl<'de> Deserialize<'de> for ItemKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<ItemKey, D::Error> {
        match Value::deserialize(d)? {
            Value::Number(n) => Ok(ItemKey(n.to_string())),
            Value::String(s) => Ok(ItemKey(s)),
            v => Err(D::Error::custom(format!("an item is said by its number, not {v}"))),
        }
    }
}

impl PartialSchema for ItemKey {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new().schema_type(SchemaType::from_iter([Type::Integer, Type::String])).into()
    }
}

impl ToSchema for ItemKey {}

impl std::ops::Deref for ItemKey {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
}

impl Board {
    pub(super) fn next_n(&mut self) -> u32 {
        self.index.last_n += 1;
        self.index.last_n
    }

    /// The oldest first, those of a board from before there were numbers. -> whether any was without one.
    pub(super) fn number_items(&mut self) -> bool {
        let trashed = self.trash.all().map(|g| g.was.n);
        self.index.last_n = self.index.items.iter().map(|i| i.n).chain(trashed).fold(self.index.last_n, u32::max);
        let mut taken: Map<u32, ()> = Map::default();
        let mut without: Vec<usize> = vec![];
        for (at, i) in self.index.items.iter().enumerate() {
            if i.n == 0 || taken.insert(i.n, ()).is_some() {
                without.push(at);
            }
        }
        without.sort_by_key(|&at| { let id = &self.index.items[at].id; (id.len(), id.clone()) });
        for &at in &without {
            self.index.items[at].n = self.next_n();
        }
        !without.is_empty()
    }

    /// For an item that's put back: its own number, unless it has none or another has it now.
    pub(super) fn number_for(&mut self, n: u32) -> u32 {
        if n == 0 || self.by_n.get(&n).is_some_and(|id| self.by_id.contains_key(id)) { self.next_n() } else { n }
    }

    /// By its number (`412`, `#412`) or its id.
    pub fn find_item(&self, key: &str) -> Result<&Item> {
        let key = key.trim();
        let n = key.strip_prefix('#').unwrap_or(key).parse::<u32>().ok();
        let id = if self.by_id.contains_key(key) { Some(key) } else { n.and_then(|n| self.by_n.get(&n)).map(String::as_str) };
        if let Some(i) = id.and_then(|id| self.item(id)) {
            return Ok(i);
        }
        let said = if n.is_some() { format!("#{}", key.trim_start_matches('#')) } else { format!("\"{key}\"") };
        let gone = self.trash.all().find(|g| g.was.id == key || n.is_some_and(|n| g.was.n == n));
        Err(Error::not_found(match gone {
            Some(g) => format!("{} was deleted (it's in the trash, and can be restored)", called(&g.was, None)),
            None => format!("there's no item {said} on the board {} (search or get_items finds them)", self.name()),
        }))
    }
}
