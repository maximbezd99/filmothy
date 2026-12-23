//! Timelines: video edits, each an item whose file holds tracks of clips of other items. One is checked
//! before it's kept, so only a file changed outside the app can hold a wrong one.

mod check;
mod diff;
mod group;
mod handles;
mod model;
mod ops;
mod place;
mod plan;
mod rules;

pub use diff::changes;
pub use model::{Clip, ClipFit, Timeline, Track, TrackKind, shape_of};
pub use ops::{Op, read_ops, shape};
pub use place::Mode;
pub use rules::secs;

use place::ClipSource;
use plan::ClipMedia;

use super::changes::Effect;
use super::names::{relative, unique_path};
use super::{Board, Item, Kind, Place, TIMELINE_PANEL, TIMELINES_DIR, sanitize};
use crate::error::{Error, ErrorKind, Result};
use crate::media::render::Plan;
use std::{fs, path::Path};

impl Board {
    pub fn add_timeline(&mut self, name: &str, tl: Timeline, place: Place) -> Result<Item> {
        let tl = check::checked(tl, &|i, f| self.clip_source(i, f), None)?;
        let w = place.w.unwrap_or(Kind::Timeline.default_width()).max(200.0);
        let h = w * tl.height as f64 / tl.width as f64 + TIMELINE_PANEL;
        let place = self.resolve_place(place, w, h)?;
        let page = self.page_for(place.page.as_deref())?;
        let name = name.trim();
        let name = if name.is_empty() { "Timeline" } else { name };
        let dest = unique_path(&self.root.join(TIMELINES_DIR), &sanitize(&name.to_lowercase(), "timeline"), "json");
        let file = relative(TIMELINES_DIR, &dest);
        self.forget(&file);
        fs::write(&dest, pretty(&tl))?;
        self.changes.files.push(Effect::Made(file.clone()));
        let at = self.place(&place, &page);
        let mut item = self.new_item(Kind::Timeline, file, at, w, page);
        item.caption = name.chars().take(80).collect();
        self.push(item.clone());
        Ok(item)
    }

    pub fn timeline(&self, id: &str) -> Result<(Item, Timeline)> {
        let item = self.find_item(id)?;
        if item.kind != Kind::Timeline {
            return Err(Error::invalid(format!("item #{} is a {:?}, not a timeline", item.n, item.kind).to_lowercase()));
        }
        let tl = parse(&self.read_text(item))?;
        Ok((item.clone(), tl))
    }

    /// `base`: start from the timeline as it was at an earlier revision, to go back to it.
    /// `rev`: refuse if it isn't at that revision any more.
    pub fn try_edit(&self, id: &str, base: Option<Timeline>, ops: &[Op], rev: Option<u64>) -> Result<Edited> {
        let (item, before) = self.timeline(id)?;
        same_rev(&before, rev)?;
        let find = |i: &str, f: &str| self.clip_source(i, f);
        let start = match base {
            Some(b) => check::checked(b, &find, Some(&before))?,
            None => before.clone(),
        };
        let ops: Vec<Op> = ops.iter().map(|o| self.with_ids(o.clone())).collect();
        let (mut after, did) = ops::apply(&start, &ops, &find)?;
        after.rev = before.rev + 1;
        Ok(Edited { item, before, after, did })
    }

    /// A clip keeps its item's id, whatever it was said by.
    fn with_ids(&self, mut op: Op) -> Op {
        if let Op::AddClip { item, .. } | Op::UpdateClip { item: Some(item), .. } = &mut op
            && let Ok(i) = self.find_item(item) {
                *item = i.id.clone();
            }
        op
    }

    pub fn keep_edit(&mut self, e: &Edited) -> Result<()> {
        self.keep_timeline(&e.item, &e.after)
    }

    pub fn replace_timeline(&mut self, id: &str, tl: Timeline, rev: Option<u64>) -> Result<(Item, Timeline)> {
        let (item, now) = self.timeline(id)?;
        same_rev(&now, rev)?;
        let mut tl = check::checked(tl, &|i, f| self.clip_source(i, f), Some(&now))?;
        tl.rev = now.rev + 1;
        self.keep_timeline(&item, &tl)?;
        Ok((item, tl))
    }

    fn keep_timeline(&mut self, item: &Item, tl: &Timeline) -> Result<()> {
        self.rewrite(item, &pretty(tl))?;
        self.changed(&item.id);
        Ok(())
    }

    /// -> also its clips that can't be rendered, and why.
    pub fn timeline_plan(&self, id: &str) -> Result<(Plan, Vec<String>)> {
        let (_, tl) = self.timeline(id)?;
        Ok(plan::plan_of(&tl, &|i, f| self.clip_media(i, f)))
    }

    pub fn clip_item(&self, item: &str, file: &str) -> Option<&Item> {
        self.find_item(item).ok().or_else(|| (!file.is_empty()).then(|| self.places(file).next()).flatten())
    }

    fn clip_source(&self, item: &str, file: &str) -> Result<ClipSource> {
        let it = match self.clip_item(item, file) { Some(i) => i, None => self.find_item(item).map_err(|e| Error::invalid(e.msg))? };
        Ok(ClipSource { kind: it.kind, file: it.file.clone(), seconds: it.seconds })
    }

    fn clip_media(&self, item: &str, file: &str) -> Option<ClipMedia> {
        let it = self.clip_item(item, file)?;
        let path = self.root.join(&it.file);
        if !path.is_file() {
            return None;
        }
        let text = if it.kind == Kind::Text { self.read_text(it).to_string() } else { String::new() };
        Some(ClipMedia { kind: it.kind, path, text })
    }
}

pub struct Edited {
    pub item: Item,
    pub before: Timeline,
    pub after: Timeline,
    pub did: Vec<String>,
}

pub fn parse(text: &str) -> Result<Timeline> {
    serde_json::from_str(text).map_err(|e| Error::new(ErrorKind::Unreadable, format!("the timeline's file can't be read: {e}")))
}

fn same_rev(now: &Timeline, rev: Option<u64>) -> Result<()> {
    match rev {
        Some(r) if r != now.rev => Err(Error::new(ErrorKind::Conflict, format!(
            "the timeline changed since revision {r} (it's at {} now): read it again, then edit", now.rev))),
        _ => Ok(()),
    }
}

fn pretty(tl: &Timeline) -> String {
    serde_json::to_string_pretty(tl).expect("a timeline can be written") + "\n"
}

pub fn item_name(it: &Item) -> String {
    if !it.caption.is_empty() {
        return it.caption.chars().take(60).collect();
    }
    Path::new(&it.file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
