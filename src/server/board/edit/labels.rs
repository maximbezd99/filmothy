//! Pages, tags and zones.

use super::{Batch, Edit};
use crate::board::layout::{GAP, Rect};
use crate::board::{Board, ItemPatch, Zone, ZonePatch};
use crate::error::{Error, Result};

impl Board {
    pub(super) fn change_labels(&mut self, op: Edit, batch: &mut Batch) -> Result<String> {
        match op {
            Edit::AddPage { page } => Ok(format!("added the page {}", self.add_page(&page)?.name)),
            Edit::RenamePage { page, name } => {
                let was = self.page_named(&page)?.name.clone();
                Ok(format!("renamed the page {was} to {}", self.rename_page(&page, &name)?.name))
            }
            Edit::DeletePage { page } => {
                let name = self.page_named(&page)?.name.clone();
                Ok(format!("deleted the page {name} with its {} items", self.delete_page(&page)?))
            }
            Edit::AddTag { tag, color, skip } => {
                if let Some(t) = self.find_tag(&tag) {
                    return Err(Error::invalid(format!("there's a tag {} already: change it with update_tag", t.name)));
                }
                let t = self.add_tag(&tag, color)?;
                if skip { self.update_tag(&t.id, None, None, Some(true))?; }
                Ok(format!("added the tag {}", t.name))
            }
            Edit::UpdateTag { tag, name, color, skip } => self.change_tag(&tag, name, color, skip),
            Edit::MergeTag { tag, into } => self.merge_tag(&tag, &into),
            Edit::DeleteTag { tag } => {
                let t = self.tag_named(&tag)?.clone();
                let (n, z) = (self.items().iter().filter(|i| i.tags.contains(&t.id)).count(), self.zones().iter().filter(|z| z.tag == t.id).count());
                self.delete_tag(&t.id)?;
                Ok(format!("deleted the tag {}: it was on {n} items and {z} zones (deleted too)", t.name))
            }
            Edit::AddZone { tag, page, x, y, width, height, around } => {
                let (page, at) = match (around, [x, y, width, height]) {
                    (Some(which), [None, None, None, None]) => {
                        let ids = self.meant(&which, None, batch)?.ids;
                        self.around(&ids)?
                    }
                    (None, [Some(x), Some(y), Some(w), Some(h)]) => (page.unwrap_or_else(|| self.pages()[0].id.clone()), [x, y, w, h]),
                    _ => return Err(Error::invalid("a zone is at x, y, width and height, or `around` items: one of the two")),
                };
                let z = self.add_zone(&tag, Some(&page), at, None)?;
                Ok(format!("added {}", self.zone_said(&z)))
            }
            Edit::UpdateZone { zone, page, tag, x, y, width, height, move_items } => {
                let id = self.zone_in(&zone, page.as_deref())?.id.clone();
                let z = self.update_zone(&id, ZonePatch { x, y, w: width, h: height, tag, move_items, items: None })?;
                Ok(format!("changed {}", self.zone_said(&z)))
            }
            Edit::DeleteZone { zone, page } => {
                let z = self.zone_in(&zone, page.as_deref())?.clone();
                let said = self.zone_said(&z);
                self.delete_zone(&z.id)?;
                Ok(format!("deleted {said}: they stay where they are, without its tag"))
            }
            other => Err(Error::internal(format!("{} isn't about pages, tags or zones", other.name()))),
        }
    }

    fn change_tag(&mut self, tag: &str, name: Option<String>, color: Option<crate::board::TagColor>, skip: Option<bool>) -> Result<String> {
        let was = self.tag_named(tag)?.clone();
        if let Some(other) = name.as_deref().and_then(|n| self.find_tag(n)).filter(|o| o.id != was.id) {
            return Err(Error::invalid(format!("there's a tag {} already: merge_tag makes them one", other.name)));
        }
        let t = self.update_tag(&was.id, name.as_deref(), color, skip)?;
        Ok(format!("changed the tag {}{}{}", t.name, if t.name == was.name { String::new() } else { format!(" (was {})", was.name) },
            if t.skip { ", which is left out of what's read" } else { "" }))
    }

    fn merge_tag(&mut self, tag: &str, into: &str) -> Result<String> {
        let (from, to) = (self.tag_named(tag)?.clone(), self.tag_named(into)?.clone());
        if from.id == to.id {
            return Err(Error::invalid(format!("they're the same tag, {}", to.name)));
        }
        let ids: Vec<String> = self.items().iter().filter(|i| i.tags.contains(&from.id)).map(|i| i.id.clone()).collect();
        for id in &ids {
            let mut tags = self.item(id).unwrap().tags.clone();
            tags.retain(|t| *t != from.id);
            if !tags.contains(&to.id) { tags.push(to.id.clone()) }
            self.update(id, ItemPatch { tags: Some(tags), ..Default::default() })?;
        }
        let zones: Vec<String> = self.zones().iter().filter(|z| z.tag == from.id).map(|z| z.id.clone()).collect();
        for z in &zones {
            self.update_zone(z, ZonePatch { tag: Some(to.id.clone()), ..Default::default() })?;
        }
        self.delete_tag(&from.id)?;
        let all = self.items().iter().filter(|i| i.tags.contains(&to.id)).count();
        Ok(format!("merged the tag {} into {}: {} items and {} zones had it, {all} items have {} now", from.name, to.name, ids.len(), zones.len(), to.name))
    }

    fn zone_in(&self, key: &str, page: Option<&str>) -> Result<&Zone> {
        let page = page.map(|p| self.page_named(p)).transpose()?.map(|p| p.id.clone());
        self.zone_named(key, page.as_deref())
    }

    /// By its tag, if only one has it, or its id. `page`: its id.
    fn zone_named(&self, key: &str, page: Option<&str>) -> Result<&Zone> {
        let found = self.zones_called(key, page)?;
        match found[..] {
            [one] => Ok(one),
            _ => Err(Error::invalid(format!("there are {} zones \"{}\": say the page, or its id ({})", found.len(), key.trim(),
                found.iter().take(8).map(|z| format!("{}: {}", z.id, self.zone_said(z))).collect::<Vec<_>>().join("; ")))),
        }
    }

    fn around(&self, ids: &[String]) -> Result<(String, [f64; 4])> {
        let items: Vec<_> = ids.iter().filter_map(|id| self.item(id)).collect();
        if items.iter().any(|i| i.page != items[0].page) {
            return Err(Error::invalid(format!("a zone is on one page, and these are {}", self.count(&items))));
        }
        let r = Rect::around(items.iter().map(|i| self.room(i))).unwrap();
        let (x0, y0, x1, y1) = ((r.x0 - GAP).floor(), (r.y0 - GAP).floor(), (r.x1 + GAP).ceil(), (r.y1 + GAP).ceil());
        Ok((items[0].page.clone(), [x0, y0, x1 - x0, y1 - y0]))
    }

    pub fn zone_said(&self, z: &Zone) -> String {
        let n = self.items().iter().filter(|i| i.page == z.page && z.has(self.middle(i))).count();
        let (tag, page) = (self.find_tag(&z.tag).map_or("", |t| &t.name), self.find_page(&z.page).map_or("", |p| &p.name));
        format!("the zone {tag} on {page} ({:.0},{:.0} {:.0}×{:.0}, {n} items in it)", z.x, z.y, z.w, z.h)
    }
}
