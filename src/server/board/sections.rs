//! What a page's layout says without zones: its headings, what's under each, and the order it's read in.

use super::{Board, Item, Kind, Map, Zone};
use crate::error::{Error, Result};
use std::sync::Arc;

/// How much larger than most texts on its page a heading is, at least.
const LARGER: f64 = 1.4;
const HEADING_CHARS: usize = 120;
/// Half a pixel less than any limit, so that nothing's lost to rounding.
const ALL: f64 = 1e12;

/// What's under a heading: to the next one below it and the next one beside it, in the zone it's in.
pub struct Section<'a> {
    pub heading: &'a Item,
    pub words: Arc<str>,
    /// Left, top, right, bottom.
    pub at: [f64; 4],
}

impl Section<'_> {
    pub fn has(&self, i: &Item) -> bool {
        let [x0, y0, x1, y1] = self.at;
        i.id != self.heading.id && i.page == self.heading.page && i.x >= x0 && i.x < x1 && i.y >= y0 && i.y < y1
    }
}

fn font(i: &Item) -> f64 {
    i.font.unwrap_or(28.0)
}

impl Board {
    /// In reading order.
    pub fn sections(&self, page: &str) -> Vec<Section<'_>> {
        self.sections_of(page, self.items().iter().filter(|i| i.page == page && i.kind == Kind::Text).collect())
    }

    fn sections_of<'a>(&'a self, page: &str, texts: Vec<&'a Item>) -> Vec<Section<'a>> {
        let mut sizes: Vec<f64> = texts.iter().map(|i| font(i)).collect();
        sizes.sort_by(f64::total_cmp);
        let usual = sizes.get(sizes.len() / 4).copied().unwrap_or(28.0).min(28.0);
        let mut heads: Vec<(&Item, Arc<str>)> = texts.into_iter().filter(|i| font(i) >= usual * LARGER)
            .map(|i| (i, self.kept_text(i)))
            .filter(|(_, t)| { let t = t.trim(); !t.is_empty() && !t.contains('\n') && t.chars().count() <= HEADING_CHARS }).collect();
        heads.sort_by(|a, b| a.0.y.total_cmp(&b.0.y).then(a.0.x.total_cmp(&b.0.x)));
        let zones: Vec<&Zone> = self.zones().iter().filter(|z| z.page == page).collect();
        (0..heads.len()).map(|n| Section { heading: heads[n].0, words: heads[n].1.clone(), at: reach(&heads, n, &zones) }).collect()
    }

    /// The section under a heading said by its words, its number or its id.
    pub fn section(&self, key: &str, page: Option<&str>) -> Result<Section<'_>> {
        let key = key.trim();
        let heading = self.find_item(key).ok().filter(|i| i.kind == Kind::Text);
        let all: Vec<Section> = match heading.map(|h| h.page.as_str()).or(page) {
            Some(p) => self.sections(p),
            None => {
                let mut texts: Map<&str, Vec<&Item>> = Map::default();
                for i in self.items().iter().filter(|i| i.kind == Kind::Text) {
                    texts.entry(&i.page).or_default().push(i);
                }
                self.pages().iter().filter_map(|p| Some(self.sections_of(&p.id, texts.remove(p.id.as_str())?))).flatten().collect()
            }
        };
        let mut names = vec![];
        let (mut same, mut like) = (vec![], vec![]);
        let words = super::Words::phrase(key);
        for s in all {
            match heading {
                Some(h) if h.id == s.heading.id => return Ok(s),
                Some(_) => continue,
                None => {}
            }
            names.push(s.words.trim().to_string());
            if s.words.trim().to_lowercase() == key.to_lowercase() { same.push(s) } else if words.is_in(&s.words) { like.push(s) }
        }
        let mut found = if same.is_empty() { like } else { same };
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(Error::not_found(format!("there's no heading \"{key}\"{}{}", if page.is_some() { " on that page" } else { "" }, match &names[..] {
                [] => " (it has none: a heading is a line of text larger than the others)".to_string(),
                n => format!(" (headings: {})", super::nearest(key, n.iter().map(String::as_str), 6).join(" | ")),
            }))),
            n => Err(Error::invalid(format!("{n} headings match \"{key}\": say which by its number ({})",
                found.iter().take(8).map(|s| format!("#{} \"{}\"", s.heading.n, s.words.trim())).collect::<Vec<_>>().join(", ")))),
        }
    }
}

fn reach(heads: &[(&Item, Arc<str>)], n: usize, zones: &[&Zone]) -> [f64; 4] {
    let (h, line) = (heads[n].0, font(heads[n].0) * 1.5);
    let zone = zones.iter().filter(|z| z.has((h.x + 1.0, h.y + 1.0))).min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
    let mut at = zone.map_or([-ALL, h.y, ALL, ALL], |z| [z.x, h.y, z.x + z.w, z.y + z.h]);
    let inside = |i: &Item| zone.is_none_or(|z| z.has((i.x + 1.0, i.y + 1.0)));
    // A smaller heading is part of what's under this one.
    let rivals = |from: usize| heads[from..].iter().map(|r| r.0).filter(|r| r.id != h.id && font(r) >= font(h) * 0.8 && inside(r));
    let first = heads.partition_point(|r| r.0.y < h.y - line);
    for r in rivals(first).take_while(|r| r.y < h.y + line) {
        if r.x > h.x { at[2] = at[2].min(r.x) } else { at[0] = at[0].max(h.x - 1.0) }
    }
    let below = heads.partition_point(|r| r.0.y < h.y + line);
    if let Some(r) = rivals(below).find(|r| r.x < at[2] && r.x + r.w > at[0]) {
        at[3] = at[3].min(r.y);
    }
    at
}

/// Row by row, each from left to right. A row is what starts about as high as its first item.
pub fn reading_order(items: &mut [&Item]) {
    items.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let mut from = 0;
    while from < items.len() {
        let first = items[from];
        let slack = (first.height().unwrap_or(font(first) * 1.2) * 0.4).clamp(12.0, 120.0);
        let to = from + items[from..].iter().take_while(|i| i.y < first.y + slack).count().max(1);
        items[from..to].sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
        from = to;
    }
}
