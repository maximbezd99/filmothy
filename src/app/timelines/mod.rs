//! Timelines on the open board: making them, reading them (as they are, and
//! said in words for assistants), editing them, and seeing and hearing what
//! they make (`look`, `live`, `renders`).

mod describe;
mod live;
mod look;
mod renders;

pub use describe::{ClipView, Gap, TimelineView};
pub use live::LivePart;
pub use look::{FramesQuery, LevelsOut};
pub use renders::{RenderBody, RenderOut, Renders};

use super::AppState;
use super::views::item_value;
use crate::board::timeline::{Op, Timeline};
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
#[derive(Serialize, ToSchema)]
pub struct EditOut {
    /// What each edit did, in order.
    pub did: Vec<String>,
    #[serde(flatten)]
    pub view: TimelineView,
}

/// The picture size of a shape like `9:16`.
/// `1280x720` -> (1280, 720).
fn sized(size: &str) -> Result<(u32, u32)> {
    let bad = || Error::invalid(format!("size \"{size}\" isn't like 1920x1080"));
    let (w, h) = size.split_once(['x', 'X', '×']).ok_or_else(bad)?;
    Ok((w.trim().parse().map_err(|_| bad())?, h.trim().parse().map_err(|_| bad())?))
}

fn shape(aspect: &str) -> Result<(u32, u32)> {
    Ok(match aspect.trim() {
        "16:9" => (1920, 1080),
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        "4:3" => (1440, 1080),
        "3:4" => (1080, 1440),
        "21:9" => (2560, 1080),
        other => return Err(Error::invalid(format!("aspect \"{other}\" isn't one of 16:9, 9:16, 1:1, 4:5, 4:3, 3:4, 21:9: give width and height instead"))),
    })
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
                if let Err(e) = board.edit_timeline(&item.id, &ops, None) {
                    let _ = board.delete(&item.id);
                    return Err(e);
                }
            }
            Ok(item_value(board, board.item(&item.id).unwrap()))
        }).await
    }

    /// A timeline, with what's on it said plainly.
    pub async fn timeline_view(&self, id: &str) -> Result<TimelineView> {
        self.read(|b| { let (item, tl) = b.timeline(id)?; Ok(describe::view(b, &item, tl)) }).await
    }

    pub async fn edit_timeline(&self, id: &str, ops: &[Op], rev: Option<u64>) -> Result<EditOut> {
        if ops.is_empty() {
            return Err(Error::invalid("give at least one edit in ops"));
        }
        self.write(|b| {
            let (item, tl, did) = b.edit_timeline(id, ops, rev)?;
            Ok(EditOut { did, view: describe::view(b, &item, tl) })
        }).await
    }

    pub async fn replace_timeline(&self, id: &str, tl: Timeline, rev: Option<u64>) -> Result<TimelineView> {
        self.write(|b| { let (item, tl) = b.replace_timeline(id, tl, rev)?; Ok(describe::view(b, &item, tl)) }).await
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
