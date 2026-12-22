//! Timelines on the open board: making them, reading them (as they are, and
//! said in words for assistants), editing them, and seeing and hearing what
//! they make (`look`, `live`, `renders`).

mod describe;
mod history;
mod live;
mod look;
mod renders;

pub use describe::{ClipView, Gap, Since, TimelineView};
pub use live::{LiveOut, LivePart, Lives};
pub use look::{FramesQuery, LevelsOut};
pub use renders::{RenderBody, RenderOut, Renders};

use super::AppState;
use super::views::item_value;
use crate::board::timeline::{Edited, Op, Timeline, changes};
use crate::board::{Kind, Place};
use crate::error::{Error, Kind as ErrorKind, Result};
use crate::media::render::Sources;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use utoipa::ToSchema;

/// A new timeline.
#[derive(Deserialize, ToSchema, Default)]
pub struct NewTimeline {
    /// What it's called (shown on the board). Default "Timeline".
    pub name: Option<String>,
    /// Its shape: `16:9` (1920×1080, the default), `9:16` (1080×1920), `1:1`, `4:5`, `4:3`, `21:9`. Or give size, or width and height.
    pub aspect: Option<String>,
    /// An exact picture size, e.g. `1280x720`.
    pub size: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Frames a second (default 30).
    pub fps: Option<u32>,
    /// `#rrggbb` behind everything (default black).
    pub background: Option<String>,
    /// Edits to make at once, e.g. clips to put on it (see `POST /api/timelines/{id}/edit`).
    #[serde(default)]
    #[schema(value_type = Vec<Op>)]
    pub ops: Vec<serde_json::Value>,
    #[serde(flatten)]
    pub place: Place,
}

/// What an edit did.
#[derive(Serialize, ToSchema, Clone)]
pub struct EditOut {
    /// What each edit did, in order.
    pub did: Vec<String>,
    /// What's different now, a line a change: clips moved (from where to where, by how much),
    /// trimmed, added or removed, tracks changed (at most 60 lines).
    pub changes: Vec<String>,
    /// A dry run: this is what the edits would make; nothing was kept.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    #[serde(flatten)]
    pub view: TimelineView,
}

/// How an edit is made: for real or as a dry run, the key it's known by, and the revision
/// it starts from (see `edit_timeline`).
#[derive(Default)]
pub struct EditHow {
    pub dry_run: bool,
    pub key: Option<String>,
    /// Go back to how the timeline was at this revision first (undo), then make the edits.
    pub revert_to: Option<u64>,
}

/// The edits made to timelines: their last revisions (`history`), and the last edits made
/// with a key, with their answers (so that one sent again isn't made twice).
#[derive(Default)]
pub struct EditsDone {
    keyed: std::sync::Mutex<std::collections::VecDeque<(String, EditOut)>>,
    history: history::History,
}

impl EditsDone {
    const KEPT: usize = 256;

    fn get(&self, key: &str) -> Option<EditOut> {
        self.keyed.lock().unwrap().iter().find(|(k, _)| k == key).map(|(_, o)| o.clone())
    }

    fn put(&self, key: String, out: EditOut) {
        let mut q = self.keyed.lock().unwrap();
        if q.len() >= Self::KEPT {
            q.pop_front();
        }
        q.push_back((key, out));
    }
}

/// Lines of changes said with an edit, at most.
const CHANGES: usize = 60;

/// The picture size of a shape like `9:16`.
/// `1280x720` -> (1280, 720).
fn sized(size: &str) -> Result<(u32, u32)> {
    let bad = || Error::invalid(format!("size \"{size}\" isn't like 1920x1080"));
    let (w, h) = size.split_once(['x', 'X', '×']).ok_or_else(bad)?;
    Ok((w.trim().parse().map_err(|_| bad())?, h.trim().parse().map_err(|_| bad())?))
}

fn shape(aspect: &str) -> Result<(u32, u32)> {
    crate::board::timeline::shape(aspect)
}

impl AppState {
    /// ffmpeg, to render with.
    pub fn media(&self) -> Result<&Arc<Sources>> {
        self.media.as_ref().map_err(|e| Error::new(ErrorKind::Internal, format!("timelines can't be rendered: {e}")))
    }

    pub async fn create_timeline(&self, b: NewTimeline) -> Result<Value> {
        let (mut w, mut h) = shape(b.aspect.as_deref().unwrap_or("16:9"))?;
        if let Some(size) = &b.size {
            (w, h) = sized(size)?;
        }
        (w, h) = (b.width.unwrap_or(w), b.height.unwrap_or(h));
        let mut tl = Timeline::new(w, h, b.fps.unwrap_or(30));
        if let Some(bg) = b.background {
            tl.background = bg;
        }
        let name = b.name.unwrap_or_default();
        let ops = crate::board::timeline::read_ops(b.ops)?;
        self.write(|board| {
            let item = board.add_timeline(&name, tl, b.place)?;
            if !ops.is_empty() {
                // (all or nothing: a timeline whose clips can't be put on it isn't made)
                match board.try_edit(&item.id, None, &ops, None).and_then(|e| board.keep_edit(&e).map(|_| e)) {
                    Ok(e) => self.edits_done.history.record(&item.id, &e.before, &e.after, &e.did),
                    Err(e) => {
                        let _ = board.delete(&item.id);
                        return Err(e);
                    }
                }
            }
            Ok(item_value(board, board.item(&item.id).unwrap()))
        }).await
    }

    /// A timeline, with what's on it said plainly.
    pub async fn timeline_view(&self, id: &str) -> Result<TimelineView> {
        self.read(|b| { let (item, tl) = b.timeline(id)?; Ok(describe::view(b, &item, tl)) }).await
    }

    /// The same, and what changed since revision `since` (if it's given and kept).
    pub async fn timeline_since(&self, id: &str, since: Option<u64>) -> Result<TimelineView> {
        let mut v = self.timeline_view(id).await?;
        if let Some(rev) = since {
            v.since = Some(self.since(id, rev).await?);
        }
        Ok(v)
    }

    /// What changed in timeline `id` since revision `rev`.
    async fn since(&self, id: &str, rev: u64) -> Result<Since> {
        let h = &self.edits_done.history;
        let now = self.read(|b| b.timeline(id).map(|(_, tl)| tl)).await?;
        let then = if rev == now.rev { Some(now.clone()) } else { h.at(id, rev) };
        let Some(then) = then.filter(|_| rev <= now.rev) else {
            return Err(Error::invalid(format!("what changed since revision {rev} isn't known: {} of this timeline (it's at {} now). Read it whole instead (without since)", h.kept(id), now.rev)));
        };
        let lines = self.read(|b| Ok(changes(&then, &now, &|c| describe::clip_name(b, c)))).await?;
        Ok(Since { rev, changes: describe::bounded(lines, CHANGES), edits: h.after(id, rev) })
    }

    /// Make `ops` on timeline `id` (all or none). `how`: only see what they'd make (a dry run);
    /// a key that makes the same edit, sent again, be made once (its first answer is given
    /// again: an edit whose answer was lost on the way can be sent again safely); a revision
    /// to go back to first (undo).
    pub async fn edit_timeline(&self, id: &str, ops: &[Op], rev: Option<u64>, how: EditHow) -> Result<EditOut> {
        if ops.is_empty() && how.revert_to.is_none() {
            return Err(Error::invalid("give at least one edit in ops (or revert_to, a revision to go back to)"));
        }
        let base = match how.revert_to {
            Some(r) => Some(self.edits_done.history.at(id, r).ok_or_else(|| Error::invalid(format!(
                "revision {r} of this timeline isn't kept: {} (see get_timeline with since)", self.edits_done.history.kept(id))))?),
            None => None,
        };
        let back = how.revert_to.map(|r| format!("back to revision {r}"));
        let out = |b: &crate::board::Board, e: &Edited, dry_run: bool| {
            let lines = changes(&e.before, &e.after, &|c| describe::clip_name(b, c));
            let did = back.iter().cloned().chain(e.did.iter().cloned()).collect();
            EditOut { did, changes: describe::bounded(lines, CHANGES), dry_run, view: describe::view(b, &e.item, e.after.clone()) }
        };
        if how.dry_run {
            let tried = self.read(|b| Ok(b.try_edit(id, base, ops, rev).map(|e| out(b, &e, true)))).await?;
            return self.said_since(id, rev, tried).await;
        }
        let key = how.key.filter(|k| !k.trim().is_empty()).map(|k| format!("{id}\n{}", k.trim()));
        if let Some(k) = &key && let Some(done) = self.edits_done.get(k) {
            return Ok(done);
        }
        let made = self.write(|b| Ok(b.try_edit(id, base, ops, rev).and_then(|e| {
            b.keep_edit(&e)?;
            let o = out(b, &e, false);
            self.edits_done.history.record(id, &e.before, &e.after, &o.did);
            Ok(o)
        }))).await?;
        let out = self.said_since(id, rev, made).await?;
        if let Some(k) = key {
            self.edits_done.put(k, out.clone());
        }
        Ok(out)
    }

    /// An edit's answer; if it was refused because the timeline changed since `rev`, with what changed.
    async fn said_since(&self, id: &str, rev: Option<u64>, r: Result<EditOut>) -> Result<EditOut> {
        match (r, rev) {
            (Err(e), Some(rev)) if e.kind == ErrorKind::Conflict => match self.since(id, rev).await {
                Ok(s) if !s.changes.is_empty() => {
                    let again = s.edits.last().map_or(String::new(), |l| format!(". If none of that matters to your edits, send them again with rev {}", l.rev));
                    Err(Error::new(e.kind, format!("{}. What changed since: {}{again}", e.msg, s.changes.join("; "))))
                }
                _ => Err(e),
            },
            (r, _) => r,
        }
    }

    pub async fn replace_timeline(&self, id: &str, tl: Timeline, rev: Option<u64>) -> Result<TimelineView> {
        self.write(|b| {
            let (_, before) = b.timeline(id)?;
            let (item, tl) = b.replace_timeline(id, tl, rev)?;
            self.edits_done.history.record(id, &before, &tl, &["put back whole".to_string()]);
            Ok(describe::view(b, &item, tl))
        }).await
    }

    /// The timelines on the board (or on one page), said briefly.
    pub async fn timelines(&self) -> Result<Vec<Value>> {
        self.read(|b| Ok(b.items().iter().filter(|i| i.kind == Kind::Timeline).map(|i| {
            let tl = b.timeline(&i.id).ok().map(|(_, t)| t);
            serde_json::json!({
                "id": i.id, "name": i.caption, "page": i.page,
                "duration": tl.as_ref().map(Timeline::duration),
                "clips": tl.as_ref().map(|t| t.tracks.iter().map(|t| t.clips.len()).sum::<usize>()),
                "size": tl.as_ref().map(|t| format!("{}x{} at {} fps", t.width, t.height, t.fps)),
            })
        }).collect())).await
    }
}
