//! Timelines: video edits on the board. Each is an item whose file
//! (`timelines/<name>.json`) holds tracks of clips, every clip a stretch of
//! another item on the board (a video, an image, a text, a sound). Nothing is
//! copied: a clip names its item.
//!
//! A timeline is changed by edits (`Op`), made all at once or not at all, or
//! replaced whole; either way it's checked first (`check`), so its file always
//! holds a timeline that can be played. One changed outside the app is read
//! as it is, and its clips that can't be shown are said to be (`plan`).

mod check;
mod diff;
mod group;
mod keys;
mod model;
mod ops;
mod place;
mod plan;

pub use model::{Clip, ClipFit, Timeline, Track, TrackKind, shape_of};
pub use diff::changes;
pub use keys::secs;
pub use ops::{Op, read_ops, shape};
pub use place::{Mode, STILL_SECONDS, Source, fits};
pub use plan::Found;

use super::names::{relative, unique_path};
use super::{Board, Item, Kind, Place, TIMELINE_PANEL, TIMELINES_DIR, sanitize};
use crate::error::{Error, Kind as ErrorKind, Result};
use crate::media::render::Plan;
use std::{fs, path::Path};

impl Board {
    /// Add a timeline called `name`.
    pub fn add_timeline(&mut self, name: &str, tl: Timeline, place: Place) -> Result<Item> {
        let tl = check::checked(tl, &|i, f| self.clip_source(i, f), None)?;
        let w = place.w.unwrap_or(Kind::Timeline.default_width()).max(200.0);
        let h = w * tl.height as f64 / tl.width as f64 + TIMELINE_PANEL;
        let place = self.settle(place, w, h)?;
        let page = self.page_for(place.page.as_deref())?;
        let name = name.trim();
        let name = if name.is_empty() { "Timeline" } else { name };
        let dest = unique_path(&self.root.join(TIMELINES_DIR), &sanitize(&name.to_lowercase(), "timeline"), "json");
        let file = relative(TIMELINES_DIR, &dest);
        self.forget(&file);
        fs::write(&dest, pretty(&tl))?;
        let at = self.place(&place, &page);
        let (id, z) = (self.new_id(), self.next_z());
        let mut item = Item::new(id, Kind::Timeline, file, at, w, z, page);
        item.caption = name.chars().take(80).collect();
        self.push(item.clone());
        Ok(item)
    }

    /// A timeline item and its timeline, as its file says now.
    pub fn timeline(&self, id: &str) -> Result<(Item, Timeline)> {
        let item = self.item(id).ok_or_else(|| Error::not_found(format!("there's no item \"{id}\"")))?;
        if item.kind != Kind::Timeline {
            return Err(Error::invalid(format!("item {id} is a {:?}, not a timeline", item.kind).to_lowercase()));
        }
        let tl = parse(&self.read_text(item))?;
        Ok((item.clone(), tl))
    }

    /// Make `ops` on a timeline, all or none. `rev`: refuse if it isn't at that
    /// revision any more. -> the item, the timeline, and what each edit did.
    pub fn edit_timeline(&mut self, id: &str, ops: &[Op], rev: Option<u64>) -> Result<(Item, Timeline, Vec<String>)> {
        let e = self.try_edit(id, None, ops, rev)?;
        self.keep_edit(&e)?;
        Ok((e.item, e.after, e.did))
    }

    /// What `ops` would make of a timeline, without keeping it (a dry run).
    pub fn try_timeline_edit(&self, id: &str, ops: &[Op], rev: Option<u64>) -> Result<(Item, Timeline, Vec<String>)> {
        let e = self.try_edit(id, None, ops, rev)?;
        Ok((e.item, e.after, e.did))
    }

    /// What `ops` would make of a timeline, without keeping it; made on `base` (the
    /// timeline as it was at an earlier revision: going back to it) if that's given.
    pub fn try_edit(&self, id: &str, base: Option<Timeline>, ops: &[Op], rev: Option<u64>) -> Result<Edited> {
        let (item, before) = self.timeline(id)?;
        same_rev(&before, rev)?;
        let find = |i: &str, f: &str| self.clip_source(i, f);
        let start = match base {
            Some(b) => check::checked(b, &find, Some(&before))?,
            None => before.clone(),
        };
        let (mut after, did) = ops::apply(&start, ops, &find)?;
        after.rev = before.rev + 1;
        Ok(Edited { item, before, after, did })
    }

    /// Keep an edit that was tried.
    pub fn keep_edit(&mut self, e: &Edited) -> Result<()> {
        self.keep_timeline(&e.item, &e.after)
    }

    /// Put a whole new timeline in place of one (checked first).
    pub fn replace_timeline(&mut self, id: &str, tl: Timeline, rev: Option<u64>) -> Result<(Item, Timeline)> {
        let (item, now) = self.timeline(id)?;
        same_rev(&now, rev)?;
        let mut tl = check::checked(tl, &|i, f| self.clip_source(i, f), Some(&now))?;
        tl.rev = now.rev + 1;
        self.keep_timeline(&item, &tl)?;
        Ok((item, tl))
    }

    fn keep_timeline(&mut self, item: &Item, tl: &Timeline) -> Result<()> {
        let path = self.root.join(&item.file);
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, pretty(tl))?;
        fs::rename(&tmp, &path)?;
        self.forget(&item.file);
        self.changed(&item.id);
        Ok(())
    }

    /// What a timeline shows and plays, to render it. -> the plan, and its clips
    /// that can't be rendered and why.
    pub fn timeline_plan(&self, id: &str) -> Result<(Plan, Vec<String>)> {
        let (_, tl) = self.timeline(id)?;
        Ok(plan::plan_of(&tl, &|i, f| self.clip_found(i, f)))
    }

    /// A clip's item: by id, or else any item showing its file.
    pub fn clip_item(&self, item: &str, file: &str) -> Option<&Item> {
        self.item(item).or_else(|| (!file.is_empty()).then(|| self.places(file).next()).flatten())
    }

    fn clip_source(&self, item: &str, file: &str) -> Option<Source> {
        let it = self.clip_item(item, file)?;
        Some(Source { kind: it.kind, file: it.file.clone(), seconds: it.seconds })
    }

    fn clip_found(&self, item: &str, file: &str) -> Option<Found> {
        let it = self.clip_item(item, file)?;
        let path = self.root.join(&it.file);
        if !path.is_file() {
            return None;
        }
        let text = if it.kind == Kind::Text { self.read_text(it).to_string() } else { String::new() };
        Some(Found { kind: it.kind, path, text, name: item_name(it) })
    }
}

/// An edit worked out: the timeline item, the timeline before and after, and what each edit did.
pub struct Edited {
    pub item: Item,
    pub before: Timeline,
    pub after: Timeline,
    pub did: Vec<String>,
}

/// What a timeline's file says, as a timeline.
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

/// What an item is called, for saying what's on a timeline: its caption, its
/// text's beginning, or its file's name.
pub fn item_name(it: &Item) -> String {
    if !it.caption.is_empty() {
        return it.caption.chars().take(60).collect();
    }
    Path::new(&it.file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}
