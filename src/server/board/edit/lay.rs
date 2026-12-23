//! Placing items: moved as a group, or laid out in rows.

use super::ops::{Sort, To};
use super::{Batch, Meant};
use crate::board::layout::{GAP, Rect};
use crate::board::{Board, Item, ItemKey, ItemPatch, Kind, Place, text_height};
use crate::error::{Error, Result};
use std::collections::{HashMap, HashSet};

/// Between an item and the text above it.
const ABOVE: f64 = 8.0;

pub struct Texts {
    pub texts: Vec<String>,
    pub to: To,
    pub columns: Option<usize>,
    pub width: Option<f64>,
    pub font_size: Option<f64>,
    pub tags: Vec<String>,
}

pub struct Rows {
    pub to: To,
    pub columns: Option<usize>,
    pub sort: Option<Sort>,
    pub width: Option<f64>,
}

struct Spots {
    page: String,
    x: f64,
    y: f64,
    columns: usize,
    /// From `x`, `y`.
    cells: Vec<(f64, f64)>,
}

/// Rows of cells as wide as the widest, each row as high as its highest. -> where each goes, and the size of it all.
fn rows(sizes: &[(f64, f64)], columns: usize, gap: f64) -> (Vec<(f64, f64)>, (f64, f64)) {
    let wide = sizes.iter().map(|s| s.0).fold(0.0, f64::max);
    let (mut at, mut y) = (vec![], 0.0);
    for row in sizes.chunks(columns) {
        at.extend((0..row.len()).map(|n| (n as f64 * (wide + gap), y)));
        y += row.iter().map(|s| s.1).fold(0.0, f64::max).ceil() + gap;
    }
    let across = sizes.len().min(columns) as f64;
    (at, (across * (wide + gap) - gap, y - gap))
}

/// `frame 2` before `frame 10`.
fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out = vec![];
    let mut rest = name.trim();
    while !rest.is_empty() {
        let words = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len());
        let digits = rest[words..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - words);
        out.push((rest[..words].to_lowercase(), rest[words..words + digits].parse().unwrap_or(u64::MAX)));
        rest = &rest[words + digits..];
    }
    out
}

impl Board {
    /// Sizes are guessed for texts: a line more, so that a wrong guess doesn't make them touch.
    fn cell(&self, i: &Item, w: f64) -> (f64, f64) {
        let r = self.room(&Item { w, ..i.clone() });
        let more = if i.kind == Kind::Text { i.font.unwrap_or(28.0) * 1.2 } else { 0.0 };
        (w, r.y1 - r.y0 + more)
    }

    fn sorted(&self, m: &Meant, sort: Option<Sort>) -> Vec<Item> {
        let mut items: Vec<Item> = m.ids.iter().filter_map(|id| self.item(id)).cloned().collect();
        match sort {
            Some(Sort::Name) => items.sort_by_cached_key(|i| natural(&self.words_of(i))),
            Some(Sort::Added) => items.sort_by_key(|i| (i.added, i.n)),
            None => {}
        }
        items
    }

    /// The top left corner for a block of this size, and its page. `but`: the items that are being placed.
    fn corner(&self, to: &To, size: (f64, f64), but: &HashSet<String>, home: Option<(String, f64, f64)>) -> Result<(String, f64, f64)> {
        let moving = |i: &Item| but.contains(&i.id);
        let page = to.page.as_deref().map(|p| Ok::<_, Error>(self.page_named(p)?.id.clone())).transpose()?;
        let at = self.resolve_but(Place { page: page.clone(), ..to.clone().place(None, None, None) }, size, &moving)?;
        if to.zone.is_some() || to.below.is_some() || to.right_of.is_some() {
            return Ok((at.page.unwrap_or_default(), at.x.unwrap_or_default(), at.y.unwrap_or_default()));
        }
        if let Some((home, x, y)) = home.filter(|h| page.as_ref().is_none_or(|p| *p == h.0 && to.is_spot())) {
            return Ok((home, to.x.unwrap_or(x), to.y.unwrap_or(y)));
        }
        let page = match page {
            Some(p) => p,
            None => self.pages()[0].id.clone(),
        };
        if let (Some(x), Some(y)) = (to.x, to.y) {
            return Ok((page, x, y));
        }
        // To the right of what's there, but for what's being moved.
        let all = Rect::around(self.rooms(&page, &moving).into_iter());
        let (x, y) = all.map_or((0.0, 0.0), |r| (r.x1 + 60.0, r.y0));
        Ok((page, to.x.unwrap_or(x), to.y.unwrap_or(y)))
    }

    /// As many as fit across the zone, or about as many as there are rows.
    fn columns(&self, n: usize, to: &To, wide: f64, gap: f64) -> Result<usize> {
        if let Some(key) = &to.zone {
            let zone = self.zones_called(key, to.page.as_deref().and_then(|p| self.find_page(p)).map(|p| p.id.as_str()))?[0];
            return Ok((((zone.w - 2.0 * GAP + gap) / (wide + gap)).floor() as usize).clamp(1, n));
        }
        Ok(match n { 0..=5 => n.max(1), _ => (n as f64).sqrt().ceil() as usize })
    }

    fn spots(&self, to: &To, sizes: &[(f64, f64)], columns: Option<usize>, but: &HashSet<String>, home: Option<(String, f64, f64)>) -> Result<Spots> {
        let (gap, wide) = (to.gap.unwrap_or(GAP), sizes.iter().map(|s| s.0).fold(0.0, f64::max));
        let columns = match columns { Some(c) => c.max(1), None => self.columns(sizes.len(), to, wide, gap)? };
        let (cells, size) = rows(sizes, columns, gap);
        let (page, x, y) = self.corner(to, size, but, home)?;
        Ok(Spots { page, x, y, columns, cells })
    }

    /// Where new things of these sizes go: their page, and each one's place.
    pub fn free_spots(&self, to: &To, sizes: &[(f64, f64)], columns: Option<usize>) -> Result<(String, Vec<(f64, f64)>)> {
        let s = self.spots(to, sizes, columns, &HashSet::new(), None)?;
        Ok((s.page, s.cells.into_iter().map(|(dx, dy)| (s.x + dx, s.y + dy)).collect()))
    }

    /// Lays out what was just added.
    pub fn lay_out(&mut self, ids: &[String], to: &To, columns: Option<usize>) -> Result<()> {
        let items: Vec<Item> = ids.iter().filter_map(|id| self.item(id)).cloned().collect();
        let sizes: Vec<_> = items.iter().map(|i| self.cell(i, i.w)).collect();
        let s = self.spots(to, &sizes, columns, &ids.iter().cloned().collect(), None)?;
        for (i, (dx, dy)) in items.iter().zip(s.cells) {
            self.put(i, &s.page, (s.x + dx, s.y + dy), None)?;
        }
        Ok(())
    }

    pub(super) fn add_texts(&mut self, a: Texts, batch: &mut Batch) -> Result<String> {
        if a.texts.is_empty() || a.texts.iter().any(|t| t.trim().is_empty()) {
            return Err(Error::invalid(if a.texts.is_empty() { "give the `text`, or several in `texts`" } else { "a text is empty" }));
        }
        let to = self.placed(a.to.clone(), batch)?;
        let (w, font) = (a.width.unwrap_or(Kind::Text.default_width()).max(20.0), a.font_size.unwrap_or(28.0));
        let one = a.texts.len() == 1;
        let sizes: Vec<_> = a.texts.iter().map(|t| (w, text_height(t, font, w) + if one { 0.0 } else { font * 1.2 })).collect();
        let Spots { page, x, y, columns, cells } = self.spots(&to, &sizes, a.columns, &HashSet::new(), None)?;
        let ids = self.write_texts(&a, cells.into_iter().map(|(dx, dy)| (page.clone(), x + dx, y + dy, w)), batch)?;
        let at = format!("{x:.0},{y:.0}");
        Ok(if one { format!("added {} at {at}", self.done_to(&Meant::these(ids))) } else {
            format!("added {} in rows of {columns} from {at}", self.done_to(&Meant::these(ids)))
        })
    }

    /// Each at a page, x, y and width of its own.
    fn write_texts(&mut self, a: &Texts, places: impl Iterator<Item = (String, f64, f64, f64)>, batch: &mut Batch) -> Result<Vec<String>> {
        let tags = a.tags.iter().map(|t| Ok(self.add_tag(t, None)?.id)).collect::<Result<Vec<_>>>()?;
        let mut ids = vec![];
        for (text, (page, x, y, w)) in a.texts.iter().zip(places) {
            let place = Place { x: Some(x), y: Some(y), w: Some(w), font: a.font_size, page: Some(page), ..Default::default() };
            let id = self.add_text(text, place)?.id;
            if !tags.is_empty() {
                self.update(&id, ItemPatch { tags: Some(tags.clone()), ..Default::default() })?;
            }
            ids.push(id);
        }
        batch.keep(&ids);
        Ok(ids)
    }

    pub(super) fn add_above(&mut self, a: Texts, over: &Meant, batch: &mut Batch) -> Result<String> {
        if a.columns.is_some() || a.to != (To { gap: a.to.gap, ..Default::default() }) {
            return Err(Error::invalid("`above` says where they go already: leave out `columns` and `to` (but for its gap)"));
        }
        if a.texts.len() != over.ids.len() {
            return Err(Error::invalid(format!("`above` needs a text for each: there are {} for {}", a.texts.len(), self.list(&over.ids))));
        }
        let (font, gap) = (a.font_size.unwrap_or(28.0), a.to.gap.unwrap_or(ABOVE).max(0.0));
        let places: Vec<_> = over.ids.iter().filter_map(|id| self.item(id)).zip(&a.texts).map(|(i, text)| {
            let w = a.width.unwrap_or(i.w).max(20.0);
            (i.page.clone(), i.x, self.room(i).y0 - gap - text_height(text, font, w), w)
        }).collect();
        let ids = self.write_texts(&a, places.into_iter(), batch)?;
        Ok(format!("added {} above {}", self.done_to(&Meant::these(ids)), self.numbers(&over.ids)))
    }

    pub(super) fn move_items(&mut self, m: &Meant, by: Option<[f64; 2]>, to: Option<To>, batch: &mut Batch) -> Result<String> {
        batch.keep(&m.ids);
        let items = self.sorted(m, None);
        let to = match (by, to) {
            (Some([dx, dy]), None) => {
                for i in &items {
                    self.update(&i.id, ItemPatch { x: Some(i.x + dx), y: Some(i.y + dy), ..Default::default() })?;
                }
                return Ok(format!("moved {} by {dx:.0},{dy:.0}", self.done_to(m)));
            }
            (None, Some(to)) => self.placed(to, batch)?,
            _ => return Err(Error::invalid("say how far with `by`, or where with `to`: one of them")),
        };
        if items.iter().any(|i| i.page != items[0].page) {
            // From several pages, how they lay to each other means nothing.
            return self.arrange(m, Rows { to, columns: None, sort: None, width: None }, batch);
        }
        let all = Rect::around(items.iter().map(|i| self.room(i))).unwrap();
        let moving: HashSet<String> = m.ids.iter().cloned().collect();
        let (page, x, y) = self.corner(&to, (all.x1 - all.x0, all.y1 - all.y0), &moving, Some((items[0].page.clone(), all.x0, all.y0)))?;
        for i in &items {
            self.put(i, &page, (x + i.x - all.x0, y + i.y - all.y0), None)?;
        }
        Ok(format!("moved {} to {x:.0},{y:.0}", self.done_to(m)))
    }

    fn put(&mut self, i: &Item, page: &str, (x, y): (f64, f64), w: Option<f64>) -> Result<()> {
        let page = (i.page != page).then(|| page.to_string());
        self.update(&i.id, ItemPatch { x: Some(x), y: Some(y), w, page, ..Default::default() })
            .map(|_| ()).map_err(|e| Error::new(e.kind, format!("{}: {}", self.call(i), e.msg)))
    }

    /// `"@1"` in a place becomes the item that edit made: the last one for `below` and `right_of`.
    fn placed(&self, mut to: To, batch: &Batch) -> Result<To> {
        for side in [&mut to.below, &mut to.right_of].into_iter().flatten() {
            if let Some(n) = side.trim().strip_prefix('@') {
                *side = ItemKey(self.made_by(n, batch)?.pop().unwrap());
            }
        }
        Ok(to)
    }

    pub(super) fn arrange(&mut self, m: &Meant, a: Rows, batch: &mut Batch) -> Result<String> {
        let items = self.sorted(m, a.sort);
        let to = self.placed(a.to, batch)?;
        let sizes: Vec<_> = items.iter().map(|i| self.cell(i, a.width.unwrap_or(i.w).max(20.0))).collect();
        let moving: HashSet<String> = m.ids.iter().cloned().collect();
        let here = Rect::around(items.iter().map(|i| self.room(i))).unwrap();
        let home = items.iter().all(|i| i.page == items[0].page).then(|| (items[0].page.clone(), here.x0, here.y0));
        if home.is_none() && !to.says_page() {
            return Err(Error::invalid("they're on several pages: say where `to`, such as {\"page\": \"…\"}"));
        }
        let Spots { page, x, y, columns, cells } = self.spots(&to, &sizes, a.columns, &moving, home)?;
        for (i, (dx, dy)) in items.iter().zip(cells) {
            self.put(i, &page, (x + dx, y + dy), a.width)?;
        }
        let ids: Vec<String> = items.into_iter().map(|i| i.id).collect();
        batch.keep(&ids);
        let did = self.done_to(&Meant { ids, named: m.named, left_out: m.left_out.clone() });
        Ok(format!("laid out {did} in rows of {columns} from {x:.0},{y:.0}"))
    }

    pub(super) fn show_items(&mut self, m: &Meant, a: Rows, batch: &mut Batch) -> Result<String> {
        let mut items = self.sorted(m, a.sort);
        let to = self.placed(a.to, batch)?;
        if !to.says_page() {
            return Err(Error::invalid("say where to show them: `to`, such as {\"page\": \"Selects\"}"));
        }
        let target = self.page_meant(&to)?;
        let mut there: HashSet<String> = self.items().iter().filter(|i| i.page == target).map(|i| i.file.clone()).collect();
        let asked = items.len();
        items.retain(|i| there.insert(i.file.clone()));
        if items.is_empty() {
            return Err(Error::invalid(format!("{} already on the page \"{}\"", if asked == 1 { "it's" } else { "they're all" },
                self.find_page(&target).map_or("", |p| &p.name))));
        }
        let sizes: Vec<_> = items.iter().map(|i| self.cell(i, a.width.unwrap_or(i.w).max(20.0))).collect();
        let Spots { page, x, y, columns, cells } = self.spots(&to, &sizes, a.columns, &HashSet::new(), None)?;
        let mut ids = vec![];
        for (i, (dx, dy)) in items.iter().zip(cells) {
            let place = Place { x: Some(x + dx), y: Some(y + dy), w: a.width, page: Some(page.clone()), ..Default::default() };
            let shown = self.show_on_page(&i.id, place).map_err(|e| Error::new(e.kind, format!("{}: {}", self.call(i), e.msg)))?;
            ids.push(shown.id);
        }
        batch.keep(&ids);
        let pairs: HashMap<&str, u32> = items.iter().map(|i| (i.file.as_str(), i.n)).collect();
        let named: Vec<String> = ids.iter().filter_map(|id| self.item(id)).take(super::NUMBERED)
            .map(|i| format!("#{} (of #{})", i.n, pairs[i.file.as_str()])).collect();
        let page = self.find_page(&page).map_or(String::new(), |p| p.name.clone());
        let left = if asked > ids.len() { format!("; {} left out, as they're the same or on it already", asked - ids.len()) } else { String::new() };
        Ok(format!("showed {} on {page} too, in rows of {columns} from {x:.0},{y:.0}: {}{left}", ids.len(), named.join(" ")))
    }

    /// The page a place says, by its name or by what's on it.
    fn page_meant(&self, to: &To) -> Result<String> {
        if let Some(p) = &to.page {
            return Ok(self.page_named(p)?.id.clone());
        }
        if let Some(z) = &to.zone {
            return Ok(self.zones_called(z, None)?[0].page.clone());
        }
        Ok(self.find_item(to.below.as_deref().or(to.right_of.as_deref()).unwrap_or_default())?.page.clone())
    }
}

impl Meant {
    pub(super) fn these(ids: Vec<String>) -> Meant {
        Meant { ids, named: true, left_out: vec![] }
    }
}

