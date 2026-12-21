//! Choosing items: by page, by tag (their own, or from a zone they're in),
//! and leaving out those with a tag marked `skip`.

use super::AppState;
use crate::board::{Board, Item, Kind, Page, Tag};
use crate::error::{Error, Result};
use serde::Deserialize;
use std::{collections::HashSet, path::PathBuf};
use utoipa::IntoParams;

/// Which items to list.
#[derive(Deserialize, Default, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Pick {
    /// Only on this page (id or name).
    pub page: Option<String>,
    /// Only with this tag (name or id), whether it's their own or from a zone they're in.
    pub tag: Option<String>,
    /// Only those without any tag, so outside every zone.
    #[serde(default)]
    pub untagged: bool,
    /// Also those with a tag marked `skip`. Otherwise they're left out, unless
    /// that tag is the one asked for.
    #[serde(default)]
    pub all: bool,
}

/// The items chosen from a board.
pub struct Picked<'a> {
    pub page: Option<Page>,
    pub tag: Option<Tag>,
    pub items: Vec<&'a Item>,
    /// How many were left out because of a tag marked `skip`, by tag.
    pub left_out: Vec<(Tag, usize)>,
}

pub fn pick<'a>(b: &'a Board, q: &Pick) -> Result<Picked<'a>> {
    let asked = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let names = |n: &mut dyn Iterator<Item = &str>| n.collect::<Vec<_>>().join(", ");
    let page = asked(&q.page).map(|key| b.find_page(&key).cloned().ok_or_else(|| {
        Error::not_found(format!("there's no page called \"{key}\" (pages: {})", names(&mut b.pages().iter().map(|p| p.name.as_str()))))
    })).transpose()?;
    let tag = asked(&q.tag).map(|key| b.find_tag(&key).cloned().ok_or_else(|| {
        Error::not_found(format!("there's no tag called \"{key}\" (tags: {})", names(&mut b.tags().iter().map(|t| t.name.as_str()))))
    })).transpose()?;
    if tag.is_some() && q.untagged {
        return Err(Error::invalid("ask for a tag or for untagged items, not both"));
    }
    let skipped: Vec<&Tag> = b.tags().iter().filter(|t| t.skip && !q.all && tag.as_ref().is_none_or(|a| a.id != t.id)).collect();
    let mut left_out: Vec<(Tag, usize)> = vec![];
    let mut items = vec![];
    for i in b.items().iter().filter(|i| page.as_ref().is_none_or(|p| i.page == p.id)) {
        // Its tags: its own, and those from zones.
        let mut ids: Vec<String> = i.tags.clone();
        ids.extend(b.zone_tags(i, &b.text_of(i)));
        let has = |t: &Tag| ids.contains(&t.id);
        if tag.as_ref().is_some_and(|t| !has(t)) || (q.untagged && !ids.is_empty()) {
            continue;
        }
        if let Some(t) = skipped.iter().find(|t| has(t)) {
            match left_out.iter_mut().find(|(l, _)| l.id == t.id) {
                Some((_, n)) => *n += 1,
                None => left_out.push(((*t).clone(), 1)),
            }
            continue;
        }
        items.push(i);
    }
    Ok(Picked { page, tag, items, left_out })
}

impl AppState {
    /// The open board's items asked for, as pages get them, and how many were
    /// left out (JSON).
    pub async fn picked_json(&self, q: &Pick) -> Result<String> {
        let mut app = self.app.lock().await;
        let open = app.open.as_mut().ok_or_else(Error::no_board)?;
        let (ids, left_out) = {
            let found = pick(&open.board, q)?;
            (found.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>(), found.left_out.iter().map(|l| l.1).sum::<usize>())
        };
        // (choosing looked at the texts: one changed on disk is sent as it is now)
        self.commit(open)?;
        let items = open.views.items(ids.iter().map(String::as_str));
        Ok(format!(r#"{{"items":[{items}],"left_out":{left_out}}}"#))
    }

    /// Ids of what can be looked at among the chosen items, top to bottom.
    pub async fn image_ids(&self, q: &Pick) -> Result<Vec<String>> {
        self.read(|b| {
            let picked = pick(b, q)?;
            let mut seen = HashSet::new();   // (something on several pages: once)
            let mut imgs: Vec<&Item> = picked.items.into_iter()
                .filter(|i| (i.kind == Kind::Image || i.poster.is_some()) && seen.insert(&i.file)).collect();
            imgs.sort_by_key(|i| (i.y as i64, i.x as i64));
            Ok(imgs.iter().map(|i| i.id.clone()).collect())
        }).await
    }

    /// An image item's file, or a still from a video, for showing it to an assistant.
    pub async fn image_file(&self, id: &str) -> Result<(Item, PathBuf)> {
        self.read(|b| {
            let item = b.item(id).ok_or_else(|| Error::not_found("no such item"))?;
            let file = match item.kind {
                Kind::Image => &item.file,
                Kind::Video => item.poster.as_ref().ok_or_else(|| Error::invalid(if item.frames.is_none() {
                    "a video with no still to show yet: its keyframes are still being taken, try again in a minute"
                } else {
                    "a video with no still to show yet (one is made when the board is open in a browser)"
                }))?,
                Kind::Text | Kind::Audio | Kind::Timeline => return Err(Error::invalid(format!("item {id} is not an image"))),
            };
            let path = b.resolve(file).ok_or_else(|| Error::not_found("image file is missing"))?;
            Ok((item.clone(), path))
        }).await
    }

    /// A video's keyframes, as (seconds, file): at most `max`, spread evenly
    /// (the first and the last among them).
    pub async fn keyframe_files(&self, item: &Item, max: usize) -> Vec<(f64, PathBuf)> {
        let Some(frames) = item.frames.as_ref() else { return vec![] };
        let n = frames.len();
        let chosen: Vec<_> = if n <= max { frames.iter().collect() } else { (0..max).map(|k| &frames[k * (n - 1) / (max - 1).max(1)]).collect() };
        self.read(|b| Ok(chosen.into_iter().filter_map(|f| Some((f.t, b.resolve(&f.file)?))).collect())).await.unwrap_or_default()
    }
}
