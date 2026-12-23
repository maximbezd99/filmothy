use super::AppState;
use crate::board::{Board, Item, Pick, pick, reading_order};
use crate::error::Result;
use std::path::PathBuf;

/// In reading order, page by page; or the last added first.
pub fn in_order(b: &Board, items: &mut [&Item], newest: bool) {
    if newest { items.sort_by_key(|i| std::cmp::Reverse(i.n)) } else { in_reading_order(b, items) }
}

/// Page by page, in the pages' order.
pub fn in_reading_order(b: &Board, items: &mut [&Item]) {
    let place: std::collections::HashMap<&str, usize> = b.pages().iter().enumerate().map(|(n, p)| (p.id.as_str(), n)).collect();
    let at = |i: &Item| place.get(i.page.as_str()).copied().unwrap_or(usize::MAX);
    items.sort_by_key(|i| at(i));
    items.chunk_by_mut(|x, y| x.page == y.page).for_each(reading_order);
}

impl AppState {
    /// `from`: the place of the first one, 1 being the first.
    pub async fn picked_json(&self, q: &Pick, newest: bool, from: usize, limit: usize) -> Result<String> {
        let mut app = self.app.lock().await;
        let on = self.named(&mut app)?;
        let (ids, total, left_out) = {
            let mut found = pick(&on.board, q)?;
            in_order(&on.board, &mut found.items, newest);
            let ids = found.items.iter().skip(from.saturating_sub(1)).take(limit).map(|i| i.id.clone()).collect::<Vec<_>>();
            (ids, found.items.len(), found.left_out.iter().map(|l| l.1).sum::<usize>())
        };
        self.commit(on)?;
        let items = on.views.items(ids.iter().map(String::as_str));
        Ok(format!(r#"{{"total":{total},"left_out":{left_out},"items":[{items}]}}"#))
    }

    /// (seconds, file), spread evenly.
    pub async fn keyframe_files(&self, item: &Item, max: usize) -> Vec<(f64, PathBuf)> {
        let Some(frames) = item.frames.as_ref() else { return vec![] };
        let n = frames.len();
        let chosen: Vec<_> = if n <= max { frames.iter().collect() } else { (0..max).map(|k| &frames[k * (n - 1) / (max - 1).max(1)]).collect() };
        self.read(|b| Ok(chosen.into_iter().filter_map(|f| Some((f.t, b.resolve(&f.file)?))).collect())).await.unwrap_or_default()
    }
}
