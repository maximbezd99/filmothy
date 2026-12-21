//! Zones: rectangles on a page that give their tag to what's in them.

use super::{Board, Item, Zone, ZonePatch};
use crate::error::{Error, Result};
use std::collections::HashSet;

impl Board {
    /// Ids of the tags an item gets from the zones it's in (`text`: of a text item).
    pub fn zone_tags(&self, item: &Item, text: &str) -> Vec<String> {
        let at = item.middle(text);
        let mut tags: Vec<String> = vec![];
        for z in self.index.zones.iter().filter(|z| z.page == item.page && z.has(at)) {
            if !tags.contains(&z.tag) {
                tags.push(z.tag.clone());
            }
        }
        tags
    }

    /// The items in a zone, by id.
    fn items_in(&self, zone: &Zone) -> Vec<String> {
        self.index.items.iter().filter(|i| i.page == zone.page)
            .filter(|i| zone.has(i.middle(&self.text_of(i))))
            .map(|i| i.id.clone()).collect()
    }

    /// What's in a zone gets a tag from it, or loses one: show those again.
    pub(super) fn changed_in(&mut self, zone: &Zone) {
        for id in self.items_in(zone) {
            let file = self.item(&id).unwrap().file.clone();
            self.changed_file(&file);
        }
    }

    /// The tag a zone should have: by id or name, made if there's none yet.
    fn zone_tag(&mut self, key: &str) -> Result<String> {
        match self.find_tag(key) {
            Some(t) => Ok(t.id.clone()),
            None => Ok(self.add_tag(key, None)?.id),
        }
    }

    /// `id`: the one it had, when it's put back (undo).
    pub fn add_zone(&mut self, tag: &str, page: Option<&str>, at: [f64; 4], id: Option<String>) -> Result<Zone> {
        let [x, y, w, h] = at;
        if !at.iter().all(|v| v.is_finite()) || w < 20.0 || h < 20.0 {
            return Err(Error::invalid("a zone is at least 20 by 20 px"));
        }
        if id.as_ref().is_some_and(|id| self.index.zones.iter().any(|z| &z.id == id)) {
            return Err(Error::invalid("that zone is still there"));
        }
        let page = self.page_for(page)?;
        let id = id.unwrap_or_else(|| self.new_id());
        let zone = Zone { id, page, tag: self.zone_tag(tag)?, x, y, w, h };
        self.index.zones.push(zone.clone());
        self.changed_in(&zone);
        self.changed_board();
        Ok(zone)
    }

    pub fn update_zone(&mut self, id: &str, p: ZonePatch) -> Result<Zone> {
        let n = self.index.zones.iter().position(|z| z.id == id).ok_or_else(|| Error::not_found("no such zone"))?;
        let old = self.index.zones[n].clone();
        let mut zone = Zone {
            x: p.x.unwrap_or(old.x), y: p.y.unwrap_or(old.y),
            w: p.w.unwrap_or(old.w).max(20.0), h: p.h.unwrap_or(old.h).max(20.0), ..old.clone()
        };
        if let Some(t) = &p.tag {
            zone.tag = self.zone_tag(t)?;
        }
        self.changed_in(&old);
        let along: HashSet<String> = p.items.unwrap_or_else(|| if p.move_items { self.items_in(&old) } else { vec![] }).into_iter().collect();
        let moved: Vec<String> = self.index.items.iter_mut().filter(|i| i.page == old.page && along.contains(&i.id))
            .map(|i| { i.x += zone.x - old.x; i.y += zone.y - old.y; i.id.clone() })
            .collect();
        for i in moved {
            self.changed(&i);
        }
        self.index.zones[n] = zone.clone();
        self.changed_in(&zone);
        self.changed_board();
        Ok(zone)
    }

    /// Remove a zone (what's in it stays, without the zone's tag).
    pub fn delete_zone(&mut self, id: &str) -> Result<()> {
        let n = self.index.zones.iter().position(|z| z.id == id).ok_or_else(|| Error::not_found("no such zone"))?;
        let zone = self.index.zones.remove(n);
        self.changed_in(&zone);
        self.changed_board();
        Ok(())
    }
}
