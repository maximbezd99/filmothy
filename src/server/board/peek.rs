//! A board's summary for the home screen, read without loading it.

use super::{INDEX_FILE, Index, Item, Kind};
use std::{collections::HashSet, fs, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct Peek {
    pub count: usize,
    pub previews: Vec<String>,
}

pub fn read(dir: &Path) -> Option<Peek> {
    let index: Index = serde_json::from_str(&fs::read_to_string(dir.join(INDEX_FILE)).ok()?).ok()?;
    Some(of(&index.items))
}

pub fn of(items: &[Item]) -> Peek {
    // Something on several pages counts once.
    let mut seen = HashSet::new();
    let items: Vec<&Item> = items.iter().filter(|i| seen.insert(&i.file)).collect();
    let mut images: Vec<(i64, &String)> = items.iter().filter_map(|i| match i.kind {
        Kind::Image => Some((i.z, &i.file)),
        Kind::Video => i.poster.as_ref().map(|p| (i.z, p)),
        Kind::Text | Kind::Audio | Kind::Timeline | Kind::Character => None,
    }).collect();
    images.sort_by_key(|i| std::cmp::Reverse(i.0));
    Peek {
        count: items.len(),
        previews: images.iter().take(4).map(|i| i.1.clone()).collect(),
    }
}
