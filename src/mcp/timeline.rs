//! The timeline tools: making video edits from what's on the board, looking at
//! and listening to them, and rendering them.

use super::present::text_result;
use crate::app::{FramesQuery, NewTimeline, RenderBody, RenderOut, Shared};
use crate::board::Place;
use crate::board::timeline::{Op, read_ops};
use crate::error::{Error, Result};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct CreateTimeline {
    /// What it's called (shown on the board).
    pub name: Option<String>,
    /// `16:9` (1920x1080, the default), `9:16` (1080x1920, for phones), `1:1`, `4:5`, `4:3`, `3:4` or `21:9`.
    pub aspect: Option<String>,
    /// Or an exact picture size, e.g. `1280x720`.
    pub size: Option<String>,
    /// Frames a second (default 30).
    pub fps: Option<u32>,
    /// Background colour `#rrggbb` (default black).
    pub background: Option<String>,
    /// Edits to make at once (as in edit_timeline), e.g. the clips to put on it.
    #[schema(value_type = Option<Vec<Object>>)]
    pub ops: Option<Vec<Value>>,
    /// Page name (or id) to put it on (default: the first page).
    pub page: Option<String>,
    /// Left edge on the board, in canvas px. Omit (with y) to auto-place.
    pub x: Option<f64>,
    /// Top edge on the board.
    pub y: Option<f64>,
    /// Put it in a free spot in this zone (its tag, or its id).
    pub zone: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct TimelineId {
    /// The timeline's item id. Leave it out to list the board's timelines.
    pub id: Option<String>,
    /// Also say what changed since this revision (yours, or the user's edits in the page): each
    /// clip moved, trimmed, added or removed, and what each edit since did.
    pub since: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct EditTimeline {
    /// The timeline's item id.
    pub id: String,
    /// The edits, made in order, all or none. Each is an object with `op`.
    /// Say a track by its name (`V1`), id (`t1`) or place (`0` is the top); a clip by its id (`c3`),
    /// its place on its track (`V1#2` the second, `V1#-1` the last) or a moment (`V1@12.5`, the
    /// clip on V1 at 12.5 s; good for a part made by split_clip earlier in the same list).
    /// Times are seconds. `?`: may be left out.
    /// - `add_clip` {item, track?, start?, duration?, from?, volume?, fit?, mode?}: put a board item on a track.
    ///   track: a track, or `new` (a track of its own); left out, the first that fits. start: after the
    ///   track's last clip. duration: the rest of a video or sound, 3 s for an image or text. from: where
    ///   in the video or sound to start. volume 0–4 (1 as it is). fit: `contain` (whole) or `cover` (fill).
    ///   e.g. {"op":"add_clip","item":"<id>","track":"V1","start":4,"duration":2.5}
    /// - `update_clip` {clip, track?, start?, duration?, from?, volume?, fit?, mode?, item?, ripple?}: move,
    ///   trim or change a clip; give only what changes. item: show another board item in the same place
    ///   for as long. ripple: what follows on its track moves by as much as its end did.
    ///   e.g. {"op":"update_clip","clip":"V1#2","duration":3,"ripple":true}
    /// - `remove_clip` {clip, ripple?}: ripple closes the gap. e.g. {"op":"remove_clip","clip":"c4","ripple":true}
    /// - `split_clip` {clip, at}: cut in two at time at; the second part is a new clip (say it as V1@<at>).
    /// - `move_clips` {clips: [...], by? | to?, tracks?, mode?}: move clips together, `by` seconds (positive:
    ///   later, negative: earlier) or so the first starts at `to`; tracks: also that many tracks down (+) or up (-).
    ///   e.g. {"op":"move_clips","clips":["c4","c5"],"by":-1.5}
    /// - `swap_clips` {a, b}: two clips trade places (what's between moves by the difference in their
    ///   lengths). e.g. {"op":"swap_clips","a":"V1#2","b":"V1#3"}
    /// - `shift` {at, by, tracks?}: everything starting at or after `at` moves by `by` (positive makes room,
    ///   negative closes it). e.g. {"op":"shift","at":12,"by":2}
    /// - `remove_clips` {clips: [...], ripple?}
    /// - `close_gap` {track, at, all_tracks?}: what follows the gap at `at` moves back to meet what's
    ///   before it (all_tracks: on every track). e.g. {"op":"close_gap","track":"V1","at":7.5}
    /// - `add_track` {kind: video|audio, name?, at?}: a video track goes on top, an audio one at the bottom.
    ///   e.g. {"op":"add_track","kind":"audio","name":"Music"}
    /// - `update_track` {track, name?, muted?, hidden?, solo?, locked?, volume?}
    ///   e.g. {"op":"update_track","track":"Music","volume":0.3}
    /// - `move_track` {track, to}, `remove_track` {track}
    /// - `set` {aspect? | width? height?, fps?, background?}: aspect 16:9, 9:16, 1:1, 4:5, 4:3, 3:4 or 21:9.
    ///   e.g. {"op":"set","aspect":"9:16"}
    ///
    /// `mode` (when a clip would overlap others on its track): `fail` (default: refused, saying what's in
    /// the way), `overwrite` (cut away what it covers) or `insert` (move what follows later).
    #[serde(default)]
    #[schema(value_type = Vec<Object>)]
    pub ops: Vec<Value>,
    /// Make the edits only if the timeline is still at this revision (`rev`), so as not to undo someone
    /// else's changes (if it moved on, the error says what changed).
    pub rev: Option<u64>,
    /// Only see what the edits would make (what each would do, what would change, and the timeline
    /// after): nothing is kept.
    #[serde(default)]
    pub dry_run: bool,
    /// Undo: put the timeline back as it was at this revision first (as a new revision), then make
    /// `ops` (if any). The revision before your last edit is its `rev` - 1. The app keeps each
    /// timeline's last 50 or so revisions, made since it started.
    pub revert_to: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct ViewTimeline {
    /// The timeline's item id.
    pub id: String,
    /// One frame at this time (seconds).
    pub t: Option<f64>,
    /// Or frames at exactly these times (at most 48).
    pub times: Option<Vec<f64>>,
    /// Or `count` frames evenly spread from `from` to `to` (default: 8 over all of it).
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub count: Option<u32>,
    /// Width of each frame in pixels (default: 960 for one frame, 320 for several).
    pub width: Option<u32>,
}

#[derive(Deserialize, ToSchema)]
pub struct TimelineLevels {
    /// The timeline's item id.
    pub id: String,
    /// From/to seconds (default: all of it).
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// Seconds in each stretch (default 0.5).
    pub step: Option<f64>,
}

#[derive(Deserialize, ToSchema)]
pub struct RenderTimeline {
    /// The timeline's item id.
    pub id: String,
    /// From/to seconds (default: all of it).
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// At most this wide, in pixels (default: full size). Smaller renders quicker.
    pub width: Option<u32>,
    /// Put the video on the board beside the timeline (default: yes for all of it, no for a part).
    pub add_to_board: Option<bool>,
    /// Wait up to this many seconds for it to finish (default 60, at most 300). 0: don't wait.
    pub wait: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct CheckRender {
    /// The render's id.
    pub id: String,
    /// Wait up to this many seconds for it to finish (default 0, at most 300).
    pub wait: Option<u64>,
    /// Stop it.
    #[serde(default)]
    pub stop: bool,
}

pub async fn call(s: &Shared, name: &str, a: Value) -> Option<Result<Value>> {
    Some(match name {
        "create_timeline" => create(s, read(a)).await,
        "get_timeline" => get(s, read(a)).await,
        "edit_timeline" => edit(s, read(a)).await,
        "view_timeline" => view(s, read(a)).await,
        "timeline_levels" => levels(s, read(a)).await,
        "render_timeline" => render(s, read(a)).await,
        "check_render" => check(s, read(a)).await,
        _ => return None,
    })
}

fn read<T: serde::de::DeserializeOwned>(a: Value) -> Result<T> {
    serde_json::from_value(a).map_err(|e| Error::invalid(format!("invalid arguments: {e}")))
}

fn ops(list: Vec<Value>) -> Result<Vec<Op>> {
    read_ops(list)
}

async fn create(s: &Shared, a: Result<CreateTimeline>) -> Result<Value> {
    let a = a?;
    let place = Place { x: a.x, y: a.y, page: a.page, zone: a.zone, ..Default::default() };
    let body = NewTimeline { name: a.name, aspect: a.aspect, size: a.size, width: None, height: None, fps: a.fps, background: a.background, ops: a.ops.unwrap_or_default(), place };
    let item = s.create_timeline(body).await?;
    let id = item["id"].as_str().unwrap_or_default().to_string();
    let v = s.timeline_view(&id).await?;
    Ok(text_result(&json!({ "id": id, "rev": v.timeline.timeline.rev, "summary": v.summary, "warnings": v.warnings, "x": item["x"], "y": item["y"], "page": item["page"] })))
}

async fn get(s: &Shared, a: Result<TimelineId>) -> Result<Value> {
    let a = a?;
    let Some(id) = a.id else {
        return Ok(text_result(&json!({ "timelines": s.timelines().await? })));
    };
    let v = s.timeline_since(&id, a.since).await?;
    let mut more = json!({ "timeline": v.timeline, "gaps": v.gaps, "warnings": v.warnings });
    if let Some(since) = &v.since {
        more["since"] = json!(since);
    }
    Ok(json!({ "content": [
        { "type": "text", "text": v.summary },
        { "type": "text", "text": serde_json::to_string(&more).unwrap() },
    ] }))
}

async fn edit(s: &Shared, a: Result<EditTimeline>) -> Result<Value> {
    let a = a?;
    let how = crate::app::EditHow { dry_run: a.dry_run, key: None, revert_to: a.revert_to };
    let out = s.edit_timeline(&a.id, &ops(a.ops)?, a.rev, how).await?;
    let v = out.view;
    let mut said = json!({ "did": out.did, "changes": out.changes, "rev": v.timeline.timeline.rev, "duration": v.timeline.duration, "summary": v.summary, "warnings": v.warnings });
    if out.dry_run {
        said["dry_run"] = json!("nothing was kept: this is what the edits would make");
    }
    Ok(text_result(&said))
}

async fn view(s: &Shared, a: Result<ViewTimeline>) -> Result<Value> {
    let a = a?;
    if let Some(t) = a.t {
        let (jpeg, warnings) = s.timeline_frame(&a.id, t, a.width.unwrap_or(960)).await?;
        let mut label = format!("Timeline {} at {t} s", a.id);
        if !warnings.is_empty() {
            label += &format!(" (left out: {})", warnings.join("; "));
        }
        return Ok(json!({ "content": [{ "type": "text", "text": label }, { "type": "image", "data": B64.encode(jpeg), "mimeType": "image/jpeg" }] }));
    }
    let times = a.times.map(|t| t.iter().map(f64::to_string).collect::<Vec<_>>().join(","));
    let q = FramesQuery { from: a.from, to: a.to, count: a.count, times, width: a.width };
    let (jpeg, times, warnings) = s.timeline_frames(&a.id, q).await?;
    let shown: Vec<String> = times.iter().map(|t| format!("{:.2}", t)).collect();
    let mut label = format!("Timeline {}: {} frames, left to right then down, at {} s", a.id, times.len(), shown.join(", "));
    if !warnings.is_empty() {
        label += &format!(" (left out: {})", warnings.join("; "));
    }
    Ok(json!({ "content": [{ "type": "text", "text": label }, { "type": "image", "data": B64.encode(jpeg), "mimeType": "image/jpeg" }] }))
}

async fn levels(s: &Shared, a: Result<TimelineLevels>) -> Result<Value> {
    let a = a?;
    let out = s.timeline_levels(&a.id, a.from, a.to, a.step).await?;
    // (compact: one line a stretch)
    let lines: Vec<String> = out.levels.iter().map(|l| format!("{:.2}s rms {} peak {}", l.t, l.rms_db, l.peak_db)).collect();
    Ok(text_result(&json!({ "peak_db": out.peak_db, "step": out.step, "levels_db": lines, "warnings": out.warnings })))
}

async fn render(s: &Shared, a: Result<RenderTimeline>) -> Result<Value> {
    let a = a?;
    let started = s.start_render(&a.id, RenderBody { from: a.from, to: a.to, width: a.width, add_to_board: a.add_to_board }).await?;
    Ok(text_result(&json!(wait(s, &started.id, a.wait.unwrap_or(60)).await?)))
}

async fn check(s: &Shared, a: Result<CheckRender>) -> Result<Value> {
    let a = a?;
    if a.stop {
        s.stop_render(&a.id)?;
    }
    Ok(text_result(&json!(wait(s, &a.id, a.wait.unwrap_or(0)).await?)))
}

/// A render once it's finished, or after `secs` seconds.
async fn wait(s: &Shared, id: &str, secs: u64) -> Result<RenderOut> {
    let until = std::time::Instant::now() + Duration::from_secs(secs.min(300));
    loop {
        let r = s.render_status(id)?;
        if r.status != "running" || std::time::Instant::now() >= until {
            return Ok(r);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
