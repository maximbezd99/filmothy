//! Where new things go: a place asked for, a free spot in a zone, or beside
//! everything else.

use super::{Board, Place, Zone};
use crate::error::{Error, Result};

impl Board {
    /// The stacking order that puts something on top of everything.
    pub fn next_z(&self) -> i64 {
        self.index.items.iter().map(|i| i.z).max().unwrap_or(0) + 1
    }

    /// Where to put a new item: the requested position, or else just to the
    /// right of everything already on the board.
    /// For something to be put in a zone: the same, with a free spot in it
    /// filled in. (`h` is how high it will be, about.)
    pub fn settle(&self, place: Place, w: f64, h: f64) -> Result<Place> {
        let Some(key) = place.zone.as_deref().map(str::trim).filter(|z| !z.is_empty()) else { return Ok(place) };
        if place.x.is_some() && place.y.is_some() {
            return Ok(Place { zone: None, ..place });
        }
        let page = place.page.as_deref().map(|p| self.page_for(Some(p))).transpose()?;
        let tag = self.find_tag(key).map(|t| t.id.as_str());
        let zones: Vec<&Zone> = self.index.zones.iter()
            .filter(|z| (z.id == key || Some(z.tag.as_str()) == tag) && page.as_ref().is_none_or(|p| *p == z.page)).collect();
        if zones.is_empty() {
            return Err(Error::invalid(format!("there's no zone \"{key}\"{}", if page.is_some() { " on that page" } else { "" })));
        }
        let (zone, (x, y)) = zones.into_iter().find_map(|z| self.free_spot(z, w, h).map(|at| (z, at)))
            .ok_or_else(|| Error::invalid(format!("there's no free spot of {w:.0}x{h:.0} in the zone \"{key}\": make it larger, or give x and y")))?;
        Ok(Place { x: Some(x), y: Some(y), page: Some(zone.page.clone()), zone: None, ..place })
    }

    /// The same for something that's paid for already: if there's no room (any
    /// more), it goes beside everything else.
    pub fn settle_anyway(&self, place: Place, w: f64, h: f64) -> Place {
        let mut plain = Place { zone: None, ..place.clone() };
        self.settle(place, w, h).unwrap_or_else(|_| {
            plain.page = plain.page.filter(|p| self.find_page(p).is_some());
            plain
        })
    }

    /// The page and position for something that will be added later.
    pub fn reserve(&self, place: &Place, w: f64, h: f64) -> Result<(String, f64, f64)> {
        let place = &self.settle(place.clone(), w, h)?;
        let page = self.page_for(place.page.as_deref())?;
        let (x, y) = self.place(place, &page);
        Ok((page, x, y))
    }

    /// What's taken on a zone's page, as boxes (x0, y0, x1, y1): the items
    /// there, the videos still being made, and the zones that aren't around it.
    fn taken(&self, zone: &Zone) -> Vec<(f64, f64, f64, f64)> {
        let (zx1, zy1) = (zone.x + zone.w, zone.y + zone.h);
        let items = self.index.items.iter().filter(|i| i.page == zone.page && i.x < zx1 && i.x + i.w > zone.x && i.y < zy1)
            .map(|i| {
                let text = self.text_of(i);
                let caption = if i.caption.is_empty() { 0.0 } else { 30.0 };
                (i.x, i.y, i.x + i.w, i.y + i.rough_height(&text) + caption)
            });
        let jobs = self.index.generations.iter().filter_map(|g| g.job.as_ref()).filter(|j| j.page == zone.page)
            .map(|j| (j.x, j.y, j.x + j.w, j.y + j.h));
        let zones = self.index.zones.iter()
            .filter(|z| z.page == zone.page && z.tag != zone.tag && !(z.x <= zone.x && z.y <= zone.y && z.x + z.w >= zx1 && z.y + z.h >= zy1))
            .map(|z| (z.x, z.y, z.x + z.w, z.y + z.h));
        items.chain(jobs).chain(zones).collect()
    }

    /// The first spot (from the top left) in a zone where something fits without
    /// covering anything or getting into a zone inside this one.
    fn free_spot(&self, zone: &Zone, w: f64, h: f64) -> Option<(f64, f64)> {
        const GAP: f64 = 24.0;
        let (zx1, zy1) = (zone.x + zone.w, zone.y + zone.h);
        let taken = self.taken(zone);
        // A spot is below something (or at the top), and right of something (or at the left).
        let mut ys: Vec<f64> = taken.iter().map(|b| b.3 + GAP).chain([zone.y + GAP]).filter(|y| *y >= zone.y + GAP && y + h <= zy1).collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup();
        for y in ys {
            let row: Vec<_> = taken.iter().filter(|b| b.1 < y + h + GAP && b.3 + GAP > y).collect();
            let mut x = zone.x + GAP;
            while x + w <= zx1 {
                match row.iter().filter(|b| b.0 < x + w + GAP && b.2 + GAP > x).map(|b| b.2 + GAP).reduce(f64::max) {
                    Some(next) => x = next,
                    // (whole numbers, unless that would leave the zone)
                    None => {
                        let whole = |v: f64, hi: f64| Some(v.round()).filter(|r| *r <= hi).unwrap_or(v);
                        return Some((whole(x, zx1 - w), whole(y, zy1 - h)));
                    }
                }
            }
        }
        None
    }

    /// The position asked for, or else just right of what's on the page.
    pub(super) fn place(&self, place: &Place, page: &str) -> (f64, f64) {
        if let (Some(x), Some(y)) = (place.x, place.y) {
            return (x, y);
        }
        // (videos still being made have a place too)
        let jobs = self.index.generations.iter().filter_map(|g| g.job.as_ref()).filter(|j| j.page == page);
        let taken: Vec<(f64, f64)> = self.index.items.iter().filter(|i| i.page == page)
            .map(|i| (i.x + i.w, i.y))
            .chain(jobs.map(|j| (j.x + j.w, j.y)))
            .collect();
        if taken.is_empty() {
            return (place.x.unwrap_or(0.0), place.y.unwrap_or(0.0));
        }
        let right = taken.iter().map(|t| t.0).fold(f64::NEG_INFINITY, f64::max);
        let top = taken.iter().map(|t| t.1).fold(f64::INFINITY, f64::min);
        (place.x.unwrap_or(right + 60.0), place.y.unwrap_or(top))
    }
}
