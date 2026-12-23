use super::{Board, Item, Zone, ZonePatch};
use crate::error::{Error, Result};
use std::collections::HashSet;

impl Board {
    /// Those of a tag, by its name or id, or the one with this id. `page`: its id.
    pub(super) fn zones_called(&self, key: &str, page: Option<&str>) -> Result<Vec<&Zone>> {
        let tag = self.find_tag(key).map(|t| t.id.as_str());
        let found: Vec<&Zone> = self.index.zones.iter()
            .filter(|z| (z.id == key.trim() || Some(z.tag.as_str()) == tag) && page.is_none_or(|p| z.page == p)).collect();
        if found.is_empty() { Err(self.no_zone(key, page)) } else { Ok(found) }
    }

    fn no_zone(&self, key: &str, page: Option<&str>) -> Error {
        let there: Vec<&Zone> = self.index.zones.iter().filter(|z| page.is_none_or(|p| z.page == p)).collect();
        let mut names: Vec<&str> = there.iter().filter_map(|z| self.find_tag(&z.tag)).map(|t| t.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        let on = page.and_then(|p| self.find_page(p)).map_or(format!("the board {}", self.name()), |p| format!("the page {}", p.name));
        Error::not_found(match names.len() {
            0 => format!("there's no zone \"{key}\": {on} has no zones"),
            _ => format!("there's no zone \"{key}\" on {on} (zones: {})", super::nearest(key, names.into_iter(), 10).join(", ")),
        })
    }

    pub fn zone_tags(&self, item: &Item, text: &str) -> Vec<String> {
        let mut tags: Vec<String> = vec![];
        if !self.index.zones.iter().any(|z| z.page == item.page) {
            return tags;
        }
        let at = item.middle(text);
        for z in self.index.zones.iter().filter(|z| z.page == item.page && z.has(at)) {
            if !tags.contains(&z.tag) {
                tags.push(z.tag.clone());
            }
        }
        tags
    }

    fn items_in(&self, zone: &Zone) -> Vec<String> {
        self.index.items.iter().filter(|i| i.page == zone.page)
            .filter(|i| zone.has(self.middle(i)))
            .map(|i| i.id.clone()).collect()
    }

    pub(super) fn changed_in(&mut self, zone: &Zone) {
        for id in self.items_in(zone) {
            let file = self.item(&id).unwrap().file.clone();
            self.changed_file(&file);
        }
    }

    fn zone_tag(&mut self, key: &str) -> Result<String> {
        match self.find_tag(key) {
            Some(t) => Ok(t.id.clone()),
            None => Ok(self.add_tag(key, None)?.id),
        }
    }

    /// `id`: the one it had, when a removed zone is put back.
    pub fn add_zone(&mut self, tag: &str, page: Option<&str>, at: [f64; 4], id: Option<String>) -> Result<Zone> {
        let [x, y, w, h] = at;
        super::layout::within_reach(at.map(Some))?;
        if w < 20.0 || h < 20.0 {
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
        super::layout::within_reach([p.x, p.y, p.w, p.h])?;
        let mut zone = Zone {
            x: p.x.unwrap_or(old.x), y: p.y.unwrap_or(old.y),
            w: p.w.unwrap_or(old.w).max(20.0), h: p.h.unwrap_or(old.h).max(20.0), ..old.clone()
        };
        if let Some(t) = &p.tag {
            zone.tag = self.zone_tag(t)?;
        }
        self.changed_in(&old);
        let along: HashSet<String> = match p.items {
            Some(keys) => keys.iter().map(|k| Ok(self.find_item(k)?.id.clone())).collect::<Result<_>>()?,
            None if p.move_items => self.items_in(&old).into_iter().collect(),
            None => HashSet::new(),
        };
        let moved: Vec<String> = self.index.items.iter().filter(|i| i.page == old.page && along.contains(&i.id)).map(|i| i.id.clone()).collect();
        for id in moved {
            let i = self.item_mut(&id).unwrap();
            (i.x, i.y) = (i.x + zone.x - old.x, i.y + zone.y - old.y);
            self.changed(&id);
        }
        self.index.zones[n] = zone.clone();
        self.changed_in(&zone);
        self.changed_board();
        Ok(zone)
    }

    pub fn delete_zone(&mut self, id: &str) -> Result<()> {
        let n = self.index.zones.iter().position(|z| z.id == id).ok_or_else(|| Error::not_found("no such zone"))?;
        let zone = self.index.zones.remove(n);
        self.changed_in(&zone);
        self.changed_board();
        Ok(())
    }
}
