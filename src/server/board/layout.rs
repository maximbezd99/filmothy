use super::{Board, Item, Job, Place, Zone};
use crate::error::{Error, Result};

/// Between things put next to each other, unless said otherwise.
pub const GAP: f64 = 24.0;
/// What a caption takes below its item.
const CAPTION: f64 = 30.0;

/// How far from the middle of a page something can be, and how large. Beyond, adding a pixel changes nothing.
const FAR: f64 = 1e9;

/// Refuses places and sizes no page has.
pub fn within_reach(all: impl IntoIterator<Item = Option<f64>>) -> Result<()> {
    match all.into_iter().flatten().find(|v| v.is_nan() || v.abs() > FAR) {
        Some(v) => Err(Error::invalid(format!("{v:e} px is too far: a page goes from -{FAR:.0} to {FAR:.0}"))),
        None => Ok(()),
    }
}

/// The room something takes on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn of(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x0: x, y0: y, x1: x + w, y1: y + h }
    }

    /// Whether they share more than a rounding error.
    pub fn meets(&self, o: &Rect) -> bool {
        self.x0 < o.x1 - 1.0 && o.x0 < self.x1 - 1.0 && self.y0 < o.y1 - 1.0 && o.y0 < self.y1 - 1.0
    }

    pub fn around(all: impl Iterator<Item = Rect>) -> Option<Rect> {
        all.reduce(|a, b| Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) })
    }

    pub fn moved(&self, dx: f64, dy: f64) -> Rect {
        Rect { x0: self.x0 + dx, y0: self.y0 + dy, x1: self.x1 + dx, y1: self.y1 + dy }
    }
}

impl Board {
    /// Without its caption.
    pub fn rect(&self, i: &Item) -> Rect {
        let h = if i.kind.is_words() { i.rough_height(&self.kept_text(i)) } else { i.rough_height("") };
        Rect::of(i.x, i.y, i.w, h)
    }

    /// With its caption: what must stay free for it.
    pub fn room(&self, i: &Item) -> Rect {
        let r = self.rect(i);
        Rect { y1: r.y1 + if i.caption.is_empty() || i.kind == super::Kind::Timeline { 0.0 } else { CAPTION }, ..r }
    }

    /// What's taken on a page by what `but` doesn't leave out, and by what's still being made.
    pub fn rooms(&self, page: &str, but: &dyn Fn(&Item) -> bool) -> Vec<Rect> {
        let items = self.index.items.iter().filter(|i| i.page == page && !but(i)).map(|i| self.room(i));
        let jobs = self.index.generations.iter().filter_map(|g| g.job.as_ref()).filter(|j| j.page == page).map(|j| Rect::of(j.x, j.y, j.w, j.h));
        items.chain(jobs).collect()
    }

    /// The first free spot for `room`, from where it is: down, or to the right.
    fn first_free(room: Rect, taken: &[Rect], down: bool, gap: f64) -> Rect {
        let mut at = room;
        while let Some(end) = taken.iter().filter(|t| t.meets(&at)).map(|t| if down { t.y1 } else { t.x1 }).reduce(f64::max) {
            at = if down { at.moved(0.0, end + gap - at.y0) } else { at.moved(end + gap - at.x0, 0.0) };
        }
        at
    }

    fn next_to(&self, place: Place, (w, h): (f64, f64), but: &dyn Fn(&Item) -> bool) -> Result<Place> {
        if place.below.is_some() && place.right_of.is_some() {
            return Err(Error::invalid("give `below` or `right_of`, not both"));
        }
        let down = place.below.is_some();
        let by = self.find_item(place.below.as_deref().or(place.right_of.as_deref()).unwrap_or_default())?;
        if let Some(p) = &place.page && self.page_named(p)?.id != by.page {
            return Err(Error::invalid(format!("#{} isn't on the page {p}: leave `page` out, or say another item", by.n)));
        }
        let (room, gap) = (self.room(by), place.gap.unwrap_or(GAP));
        let at = if down { Rect::of(room.x0, room.y1 + gap, w, h) } else { Rect::of(room.x1 + gap, room.y0, w, h) };
        let at = Board::first_free(at, &self.rooms(&by.page, but), down, gap);
        Ok(Place { x: Some(at.x0.round()), y: Some(at.y0.round()), page: Some(by.page.clone()), below: None, right_of: None, ..place })
    }

    /// How wide something of this shape (width by height) can be where a spot was held for it, at most as wide as that: if it's
    /// taller than was thought, it still covers nothing that the spot left free.
    pub fn width_in(&self, held: &Job, shape: f64) -> f64 {
        let caption = if held.caption.is_empty() { 0.0 } else { CAPTION };
        let (spot, whole) = (Rect::of(held.x, held.y, held.w, held.h), Rect::of(held.x, held.y, held.w, held.w / shape + caption));
        let below = self.rooms(&held.page, &|_| false).into_iter().filter(|t| t.meets(&whole) && !t.meets(&spot)).map(|t| t.y0).reduce(f64::min);
        below.map_or(held.w, |y| ((y - GAP - caption - held.y).max(held.h) * shape).round().max(20.0).min(held.w))
    }

    pub fn next_z(&self) -> i64 {
        self.index.items.iter().map(|i| i.z).max().unwrap_or(0) + 1
    }

    pub fn resolve_place(&self, place: Place, w: f64, h: f64) -> Result<Place> {
        self.resolve_but(place, (w, h), &|_| false)
    }

    /// A zone, or an item to be next to, becomes a free spot there for something of this size. `but`: items that aren't
    /// in the way, as they're being placed themselves.
    pub fn resolve_but(&self, place: Place, size: (f64, f64), but: &dyn Fn(&Item) -> bool) -> Result<Place> {
        let ways = [place.x.is_some() || place.y.is_some(), place.zone.is_some(), place.below.is_some() || place.right_of.is_some()];
        if ways.iter().filter(|w| **w).count() > 1 {
            return Err(Error::invalid("say one place: `x` and `y`, a `zone`, or `below` or `right_of` an item"));
        }
        within_reach([place.x, place.y, place.w, place.gap])?;
        if place.gap.is_some_and(|g| g < 0.0) {
            return Err(Error::invalid("`gap` is 0 or more: to lay things over each other, give `x` and `y`"));
        }
        if ways[2] {
            return self.next_to(place, size, but);
        }
        let Some(key) = place.zone.as_deref().map(str::trim).filter(|z| !z.is_empty()) else { return Ok(place) };
        let page = place.page.as_deref().map(|p| self.page_for(Some(p))).transpose()?;
        let zones = self.zones_called(key, page.as_deref()).map_err(|e| Error::invalid(e.msg))?;
        let (zone, (x, y)) = zones.iter().find_map(|z| self.free_spot(z, size, but).map(|at| (z, at))).ok_or_else(|| Error::invalid(format!(
            "there's no free spot of {:.0}×{:.0} px in the zone \"{key}\" ({:.0}×{:.0}): make the zone larger, or what goes there smaller \
             (its width, or how many are in a row)", size.0, size.1, zones[0].w, zones[0].h)))?;
        Ok(Place { x: Some(x), y: Some(y), page: Some(zone.page.clone()), zone: None, ..place })
    }

    /// For what's paid for already: if the zone has no room, it goes beside everything else.
    pub fn settle_anyway(&self, place: Place, w: f64, h: f64) -> Place {
        let mut plain = Place { zone: None, below: None, right_of: None, ..place.clone() };
        self.resolve_place(place, w, h).unwrap_or_else(|_| {
            plain.page = plain.page.filter(|p| self.find_page(p).is_some());
            plain
        })
    }

    /// The page and position for something added later.
    pub fn reserve(&self, place: &Place, w: f64, h: f64) -> Result<(String, f64, f64)> {
        let place = &self.resolve_place(place.clone(), w, h)?;
        let page = self.page_for(place.page.as_deref())?;
        let (x, y) = self.place(place, &page);
        Ok((page, x, y))
    }

    /// What's taken in a zone, from the top. Another tag's zone is, unless it's around this one.
    fn taken(&self, zone: &Zone, but: &dyn Fn(&Item) -> bool) -> Vec<Rect> {
        let (x1, y1) = (zone.x + zone.w, zone.y + zone.h);
        let zones = self.index.zones.iter()
            .filter(|z| z.page == zone.page && z.tag != zone.tag && !(z.x <= zone.x && z.y <= zone.y && z.x + z.w >= x1 && z.y + z.h >= y1))
            .map(|z| Rect::of(z.x, z.y, z.w, z.h));
        let mut all = self.rooms(&zone.page, &|i| but(i) || i.x >= x1 || i.x + i.w <= zone.x || i.y >= y1);
        all.extend(zones);
        all.sort_by(|a, b| a.y0.total_cmp(&b.y0));
        all
    }

    fn free_spot(&self, zone: &Zone, (w, h): (f64, f64), but: &dyn Fn(&Item) -> bool) -> Option<(f64, f64)> {
        let (zx1, zy1) = (zone.x + zone.w, zone.y + zone.h);
        let taken = self.taken(zone, but);
        let tallest = taken.iter().map(|r| r.y1 - r.y0).fold(0.0, f64::max);
        // The first free spot is just below something, or at the top.
        let mut ys: Vec<f64> = taken.iter().map(|r| r.y1 + GAP).chain([zone.y + GAP]).filter(|y| *y >= zone.y + GAP && y + h <= zy1).collect();
        ys.sort_by(f64::total_cmp);
        ys.dedup();
        for y in ys {
            let near = &taken[taken.partition_point(|r| r.y0 < y - GAP - tallest - 1.0)..];
            let row: Vec<_> = near.iter().take_while(|r| r.y0 < y + h + GAP).filter(|r| r.y1 + GAP > y).collect();
            let mut x = zone.x + GAP;
            while x + w <= zx1 {
                match row.iter().filter(|r| r.x0 < x + w + GAP && r.x1 + GAP > x).map(|r| r.x1 + GAP).reduce(f64::max) {
                    Some(next) => x = next,
                    None => {
                        let whole = |v: f64, hi: f64| Some(v.round()).filter(|r| *r <= hi).unwrap_or(v);
                        return Some((whole(x, zx1 - w), whole(y, zy1 - h)));
                    }
                }
            }
        }
        None
    }

    pub(super) fn place(&self, place: &Place, page: &str) -> (f64, f64) {
        if let (Some(x), Some(y)) = (place.x, place.y) {
            return (x, y);
        }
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
