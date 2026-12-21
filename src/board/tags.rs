//! Tags: named colours that items carry, given by hand or by the zones they're in.

use super::{Board, Tag, TagColor};
use crate::error::{Error, Result};

/// A tag's name as it's kept: trimmed, at most 40 characters (none if empty).
pub fn tag_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(40).collect();
    Some(name.trim_end().to_string()).filter(|n| !n.is_empty())
}

impl Board {
    /// Find a tag by id or (case-insensitive) name.
    pub fn find_tag(&self, key: &str) -> Option<&Tag> {
        let key = key.trim();
        self.index.tags.iter().find(|t| t.id == key).or_else(|| self.index.tags.iter().find(|t| t.name.eq_ignore_ascii_case(key)))
    }

    /// Add a tag, or return the existing one with that name.
    pub fn add_tag(&mut self, name: &str, color: Option<TagColor>) -> Result<Tag> {
        let name = tag_name(name).ok_or_else(|| Error::invalid("a tag needs a name"))?;
        // (names are compared as they're kept: one that's cut short may be there already)
        if let Some(t) = self.index.tags.iter().find(|t| t.name.eq_ignore_ascii_case(&name)) {
            return Ok(t.clone());
        }
        // No colour given: the next one in the palette.
        let color = color.unwrap_or(TagColor::ALL[(self.index.tags.len() + 1) % TagColor::ALL.len()]);
        let tag = Tag { id: self.new_id(), name, color, skip: false };
        self.index.tags.push(tag.clone());
        self.changed_board();
        Ok(tag)
    }

    /// Rename or recolour a tag (found by id or name), or mark it `skip`.
    pub fn update_tag(&mut self, key: &str, name: Option<&str>, color: Option<TagColor>, skip: Option<bool>) -> Result<Tag> {
        let id = self.find_tag(key).ok_or_else(|| Error::not_found("no such tag"))?.id.clone();
        let name = name.and_then(tag_name);
        if let Some(n) = &name {
            if self.index.tags.iter().any(|t| t.id != id && t.name.eq_ignore_ascii_case(n)) {
                return Err(Error::invalid(format!("there's a tag called \"{n}\" already")));
            }
        }
        let tag = self.index.tags.iter_mut().find(|t| t.id == id).unwrap();
        if let Some(n) = name {
            tag.name = n;
        }
        if let Some(c) = color {
            tag.color = c;
        }
        tag.skip = skip.unwrap_or(tag.skip);
        let tag = tag.clone();
        self.changed_board();
        Ok(tag)
    }

    /// Remove a tag (by id): take it off every item, and remove its zones.
    pub fn delete_tag(&mut self, id: &str) -> Result<()> {
        let before = self.index.tags.len();
        self.index.tags.retain(|t| t.id != id);
        if self.index.tags.len() == before {
            return Err(Error::not_found("no such tag"));
        }
        let had: Vec<String> = self.index.items.iter_mut()
            .filter(|i| i.tags.iter().any(|t| t == id))
            .map(|i| { i.tags.retain(|t| t != id); i.id.clone() })
            .collect();
        for i in had {
            self.changed(&i);
        }
        let zones: Vec<_> = self.index.zones.iter().filter(|z| z.tag == id).cloned().collect();
        self.index.zones.retain(|z| z.tag != id);
        for z in &zones {
            self.changed_in(z);
        }
        self.changed_board();
        Ok(())
    }
}
