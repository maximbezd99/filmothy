use crate::board::layout::Rect;
use crate::board::{Board, Item, Map};

/// Overlaps said one by one, and items looked at for them, at most.
const SAID: usize = 5;
const LOOKED_AT: usize = 3000;

impl Board {
    /// What lies on top of something now because of these edits, and didn't before.
    pub(super) fn new_overlaps(&self) -> Option<String> {
        let place = |i: &Item| (i.page.clone(), i.x, i.y, i.w, i.font);
        let moved: Vec<(&Item, Option<Rect>)> = self.changes.was.iter().filter_map(|(id, was)| {
            let i = self.item(id)?;
            let before = was.as_ref().filter(|w| w.item.page == i.page);
            if before.is_some_and(|w| place(&w.item) == place(i) && w.text.is_none()) {
                return None;
            }
            Some((i, before.map(|w| Rect { x0: w.item.x, y0: w.item.y, x1: w.item.x + w.item.w, y1: w.item.y + self.height_then(w) })))
        }).collect();
        let mut by_page: Map<&str, Vec<(&Item, Rect)>> = Map::default();
        for (i, _) in moved.iter().take(LOOKED_AT) {
            by_page.entry(&i.page).or_default();
        }
        for i in self.items() {
            if let Some(all) = by_page.get_mut(i.page.as_str()) {
                all.push((i, self.rect(i)));
            }
        }
        for all in by_page.values_mut() {
            all.sort_by(|a, b| a.1.x0.total_cmp(&b.1.x0));
        }
        let widest: Map<&str, f64> = by_page.iter().map(|(p, all)| (*p, all.iter().map(|a| a.1.x1 - a.1.x0).fold(0.0, f64::max))).collect();
        let was: Map<&str, Option<Rect>> = moved.iter().map(|(i, r)| (i.id.as_str(), *r)).collect();
        let mut pairs = vec![];
        for (i, before) in moved.iter().take(LOOKED_AT) {
            let (all, r) = (&by_page[i.page.as_str()], self.rect(i));
            let from = all.partition_point(|a| a.1.x0 < r.x0 - widest[i.page.as_str()]);
            for (o, at) in all[from..].iter().take_while(|a| a.1.x0 < r.x1).filter(|a| a.0.id != i.id && a.1.meets(&r)) {
                let other_before = was.get(o.id.as_str()).copied().unwrap_or(Some(*at));
                let old = before.is_some_and(|b| other_before.is_some_and(|o| o.meets(&b)));
                let twice = was.contains_key(o.id.as_str()) && o.id < i.id;
                if !old && !twice {
                    pairs.push(format!("{} on {}", self.call(i), self.call(o)));
                }
            }
        }
        let more = if pairs.len() > SAID { format!(", and {} more", pairs.len() - SAID) } else { String::new() };
        (!pairs.is_empty()).then(|| format!("these lie on each other now: {}{more}", pairs[..pairs.len().min(SAID)].join(", ")))
    }

    fn height_then(&self, was: &crate::board::State) -> f64 {
        match (&was.text, was.item.kind.is_words()) {
            (Some(t), _) => was.item.rough_height(t),
            (None, true) => self.item(&was.item.id).map_or(0.0, |i| was.item.rough_height(&self.kept_text(i))),
            (None, false) => was.item.rough_height(""),
        }
    }
}
