use super::model::{ClipFit, Timeline, TrackKind, round_us};
use super::place::{ClipChange, Find, Mode, NewClip, add_clip, new_track, split, update_clip};
use super::rules::{color, level, locked_track, no_clip, size, track_of, unlocked};
use super::{group, handles};
use crate::board::Kind;
use crate::error::{Error, Result};
use serde::Deserialize;
use utoipa::ToSchema;

/// One edit. A track is said by its id (`t1`), its name (`V1`) or its place (`0` is the top);
/// a clip by its id (`c3`), its place on its track (`V1#2`, the second; `V1#-1`, the last) or
/// the moment it's on at (`V1@12.5`). Times are in seconds, put on the timeline's frames.
#[derive(Deserialize, Clone, Debug, ToSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    /// Add a track. A video track goes on top, an audio track at the bottom, unless `at` (0 is the top) says where.
    /// e.g. `{"op":"add_track","kind":"audio","name":"Music"}`
    AddTrack { kind: TrackKind, name: Option<String>, at: Option<usize> },
    /// Change a track: give only what changes. e.g. `{"op":"update_track","track":"Music","muted":true}`
    UpdateTrack {
        #[serde(deserialize_with = "handles::one")]
        track: String,
        name: Option<String>, muted: Option<bool>, hidden: Option<bool>, solo: Option<bool>, locked: Option<bool>, volume: Option<f64>,
    },
    /// Move a track to place `to` (0 is the top).
    MoveTrack { #[serde(deserialize_with = "handles::one")] track: String, to: usize },
    /// Remove a track and its clips.
    RemoveTrack { #[serde(deserialize_with = "handles::one")] track: String },
    /// Put a board item on a track. `track`: a track, or `new` for a track of its own (a video
    /// one goes on top of the others); left out, the first track it fits on (one is added if
    /// there's none). `start`: right after the track's last clip. `duration`: the rest of a video
    /// or sound, 3 s for an image or text. `from`: where in a video or sound to start (0).
    /// `mode`: what if it overlaps clips there (`fail`).
    /// e.g. `{"op":"add_clip","item":412,"track":"V1","start":4,"duration":2.5}`
    AddClip {
        #[serde(deserialize_with = "handles::one")]
        item: String,
        #[serde(default, deserialize_with = "handles::maybe")]
        track: Option<String>,
        start: Option<f64>, duration: Option<f64>, from: Option<f64>, volume: Option<f64>, fit: Option<ClipFit>, mode: Option<Mode>,
    },
    /// Move, trim or change a clip: give only what changes (`track` moves it to another track).
    /// To trim its beginning, give `start`, `from` and `duration` together. `item`: show another
    /// board item instead, in the same place for as long (from its beginning, unless `from`).
    /// `ripple`: the clips after it on its track move by as much as its end does (a shorter
    /// clip pulls them back, a longer one pushes them later).
    /// e.g. `{"op":"update_clip","clip":"V1#2","duration":3,"ripple":true}`
    UpdateClip {
        #[serde(deserialize_with = "handles::one")]
        clip: String,
        #[serde(default, deserialize_with = "handles::maybe")]
        track: Option<String>,
        start: Option<f64>, duration: Option<f64>, from: Option<f64>, volume: Option<f64>, fit: Option<ClipFit>, mode: Option<Mode>,
        #[serde(default, deserialize_with = "handles::maybe")]
        item: Option<String>,
        #[serde(default)]
        ripple: bool,
    },
    /// Remove a clip. `ripple`: the clips after it on its track move back to close the gap.
    RemoveClip { #[serde(deserialize_with = "handles::one")] clip: String, #[serde(default)] ripple: bool },
    /// Cut a clip in two at time `at` on the timeline; the second part gets a new id (say it as `V1@<at>` in a later edit).
    SplitClip { #[serde(deserialize_with = "handles::one")] clip: String, at: f64 },
    /// Move several clips together, keeping how they sit to one another: `by` seconds (positive:
    /// later, negative: earlier), or `to`, where the first of them is to start. `tracks`: also
    /// that many tracks down (positive) or up, onto tracks of the same kind. `mode`: if they'd
    /// overlap clips that stay, `fail` (says how far they can go) or `overwrite` (cut away what they cover).
    /// e.g. `{"op":"move_clips","clips":["c4","c5"],"by":-1.5}`
    MoveClips {
        #[serde(deserialize_with = "handles::many")]
        clips: Vec<String>,
        by: Option<f64>, to: Option<f64>, #[serde(default)] tracks: i64, mode: Option<Mode>,
    },
    /// Two clips trade places: the later one starts where the earlier one started, the earlier
    /// one ends where the later one ended, and what's between them on their track moves by the
    /// difference in their lengths. On two tracks, each goes where the other was (same start, the other's track).
    /// e.g. `{"op":"swap_clips","a":"V1#2","b":"V1#3"}`
    SwapClips {
        #[serde(deserialize_with = "handles::one")]
        a: String,
        #[serde(deserialize_with = "handles::one")]
        b: String,
    },
    /// Move everything that starts at or after time `at` by `by` seconds: positive makes room
    /// there, negative closes it (refused, saying how far it can go, if something's in the way).
    /// `tracks`: only these (by default every unlocked one). A clip already on at `at` stays put.
    /// e.g. `{"op":"shift","at":12,"by":2}`
    Shift {
        at: f64, by: f64,
        #[serde(default, deserialize_with = "handles::maybe_many")]
        tracks: Option<Vec<String>>,
    },
    /// Remove several clips. `ripple`: on each track, what follows moves back to close the gaps.
    RemoveClips { #[serde(deserialize_with = "handles::many")] clips: Vec<String>, #[serde(default)] ripple: bool },
    /// Close the gap at time `at` on `track`: what follows on it moves back to meet what's before.
    /// `all_tracks`: everything after the gap on every unlocked track moves back with it.
    /// e.g. `{"op":"close_gap","track":"V1","at":5}`
    CloseGap { #[serde(deserialize_with = "handles::one")] track: String, at: f64, #[serde(default)] all_tracks: bool },
    /// Change the picture size (`width` and `height`, or `aspect`: `16:9`, `9:16`, `1:1`, `4:5`,
    /// `4:3`, `3:4`, `21:9`), the frame rate or the background (`#rrggbb`).
    /// e.g. `{"op":"set","aspect":"9:16"}`
    Set { width: Option<u32>, height: Option<u32>, aspect: Option<String>, fps: Option<u32>, background: Option<String> },
}

impl Op {
    fn name(&self) -> &'static str {
        match self {
            Op::AddTrack { .. } => "add_track",
            Op::UpdateTrack { .. } => "update_track",
            Op::MoveTrack { .. } => "move_track",
            Op::RemoveTrack { .. } => "remove_track",
            Op::AddClip { .. } => "add_clip",
            Op::UpdateClip { .. } => "update_clip",
            Op::RemoveClip { .. } => "remove_clip",
            Op::SplitClip { .. } => "split_clip",
            Op::MoveClips { .. } => "move_clips",
            Op::SwapClips { .. } => "swap_clips",
            Op::Shift { .. } => "shift",
            Op::RemoveClips { .. } => "remove_clips",
            Op::CloseGap { .. } => "close_gap",
            Op::Set { .. } => "set",
        }
    }
}

/// Each read on its own, so that the error says which one is wrong.
pub fn read_ops(list: Vec<serde_json::Value>) -> Result<Vec<Op>> {
    list.into_iter().enumerate().map(|(n, v)| {
        let what = v.get("op").and_then(serde_json::Value::as_str).unwrap_or("?").to_string();
        serde_json::from_value(v).map_err(|e| Error::invalid(format!("edit {} ({what}) can't be read: {e}. Nothing was changed.", n + 1)))
    }).collect()
}

/// -> also what each edit did.
pub fn apply(tl: &Timeline, ops: &[Op], find: Find) -> Result<(Timeline, Vec<String>)> {
    let mut out = tl.clone();
    let mut said = vec![];
    for (n, op) in ops.iter().enumerate() {
        let done = one(&mut out, op.clone(), find)
            .map_err(|e| Error::new(e.kind, format!("edit {} ({}): {}. Nothing was changed.", n + 1, op.name(), e.msg)))?;
        said.push(done);
    }
    // Adding up rounded times drifts off the frames, and an image or a text has no `from`.
    let fps = out.fps as f64;
    for c in out.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
        (c.start, c.duration) = on_frames(c.start, c.duration, out.fps);
        let src = find(&c.item, &c.file).ok();
        if src.as_ref().is_some_and(|s| matches!(s.kind, Kind::Image | Kind::Text)) {
            c.from = 0.0;
        }
        // At another frame rate, a clip that ended with its video may go a little past its end.
        if let Some(len) = src.and_then(|s| s.seconds)
            && c.from + c.duration > len + 0.5 / fps
        {
            let frames = ((len - c.from) * fps + 1e-6).floor().max(1.0);
            c.duration = round_us(frames / fps);
        }
    }
    out.rev = tl.rev + 1;
    Ok((out, said))
}

fn on_frames(start: f64, duration: f64, fps: u32) -> (f64, f64) {
    // Each end is rounded as it's written first, so that a clip's end and the next one's start come out the same.
    let f = fps as f64;
    let (a, b) = ((round_us(start) * f).round(), (round_us(start + duration) * f).round());
    (round_us(a / f), round_us((b - a) / f))
}

fn one(tl: &mut Timeline, op: Op, find: Find) -> Result<String> {
    match resolved(tl, op)? {
        Op::AddTrack { kind, name, at } => Ok(add_track(tl, kind, name, at)),
        Op::UpdateTrack { track, name, muted, hidden, solo, locked, volume } => {
            let i = track_of(tl, &track)?;
            let t = &mut tl.tracks[i];
            if let Some(v) = volume { t.volume = level(v)?; }
            if let Some(n) = name { t.name = track_name(&n)?; }
            for (to, v) in [(&mut t.muted, muted), (&mut t.hidden, hidden), (&mut t.solo, solo), (&mut t.locked, locked)] {
                if let Some(v) = v { *to = v; }
            }
            Ok(format!("changed track {} ({})", t.id, t.name))
        }
        Op::MoveTrack { track, to } => {
            let i = track_of(tl, &track)?;
            let t = tl.tracks.remove(i);
            let id = t.id.clone();
            let to = to.min(tl.tracks.len());
            tl.tracks.insert(to, t);
            Ok(format!("moved track {id} to place {to}"))
        }
        Op::RemoveTrack { track } => {
            let i = unlocked(tl, &track)?;
            let t = tl.tracks.remove(i);
            Ok(format!("removed track {} and its {} clips", t.id, t.clips.len()))
        }
        Op::AddClip { item, track, start, duration, from, volume, fit, mode } =>
            add_clip(tl, find, NewClip { item, track, times: [start, duration, from], volume, fit, mode }),
        Op::UpdateClip { clip, track, start, duration, from, volume, fit, mode, item, ripple } =>
            update_clip(tl, find, &clip, ClipChange { track, times: [start, duration, from], volume, fit, mode, item, ripple }),
        Op::RemoveClip { clip, ripple } => remove_clip(tl, &clip, ripple),
        Op::SplitClip { clip, at } => split(tl, &clip, at),
        Op::MoveClips { clips, by, to, tracks, mode } => group::move_clips(tl, &clips, (by, to), tracks, mode.unwrap_or_default()),
        Op::SwapClips { a, b } => group::swap(tl, &a, &b, find),
        Op::Shift { at, by, tracks } => group::shift(tl, at, by, tracks.as_deref()),
        Op::RemoveClips { clips, ripple } => group::remove_clips(tl, &clips, ripple),
        Op::CloseGap { track, at, all_tracks } => group::close_gap(tl, &track, at, all_tracks),
        Op::Set { width, height, aspect, fps, background } => {
            let (width, height) = match aspect {
                Some(a) if width.is_none() && height.is_none() => { let (w, h) = shape(&a)?; (Some(w), Some(h)) }
                Some(_) => return Err(Error::invalid("give aspect, or width and height, not both")),
                None => (width, height),
            };
            set(tl, width, height, fps, background)
        }
    }
}

pub fn shape(aspect: &str) -> Result<(u32, u32)> {
    Ok(match aspect.trim() {
        "16:9" => (1920, 1080),
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        "4:3" => (1440, 1080),
        "3:4" => (1080, 1440),
        "21:9" => (2560, 1080),
        other => return Err(Error::invalid(format!(
            "aspect \"{other}\" isn't one of 16:9, 9:16, 1:1, 4:5, 4:3, 3:4, 21:9: say the exact size instead \
             (`size` \"2000x1000\" when it's made, `width` and `height` in a `set` edit)"))),
    })
}

fn add_track(tl: &mut Timeline, kind: TrackKind, name: Option<String>, at: Option<usize>) -> String {
    let at = new_track(tl, kind, name.and_then(|n| track_name(&n).ok()), at);
    let track = &tl.tracks[at];
    format!("added track {} ({}) at place {at}", track.id, track.name)
}

fn remove_clip(tl: &mut Timeline, clip: &str, ripple: bool) -> Result<String> {
    let (t, c) = tl.clip(clip).ok_or_else(|| no_clip(tl, clip))?;
    if tl.tracks[t].locked {
        return Err(locked_track(&tl.tracks[t]));
    }
    let gone = tl.tracks[t].clips.remove(c);
    if ripple {
        for later in tl.tracks[t].clips.iter_mut().filter(|o| o.start >= gone.start) {
            later.start = round_us((later.start - gone.duration).max(0.0));
        }
    }
    Ok(format!("removed clip {}", gone.id))
}

fn set(tl: &mut Timeline, width: Option<u32>, height: Option<u32>, fps: Option<u32>, background: Option<String>) -> Result<String> {
    if let Some(w) = width { tl.width = size(w)?; }
    if let Some(h) = height { tl.height = size(h)?; }
    if let Some(bg) = background { tl.background = color(&bg)?; }
    if let Some(f) = fps {
        if !(1..=120).contains(&f) {
            return Err(Error::invalid("fps is 1 to 120"));
        }
        let old = tl.fps as u64;
        tl.fps = f;
        // Each end in whole frames, so that clips that met still meet, even between two of the new frames.
        let new = f as u64;
        let frame = |t: f64| ((t * old as f64).round().max(0.0) as u64 * new * 2 + old) / (2 * old);
        for c in tl.tracks.iter_mut().flat_map(|t| t.clips.iter_mut()) {
            let (a, b) = (frame(c.start), frame(c.start + c.duration));
            (c.start, c.duration) = (round_us(a as f64 / f as f64), round_us((b.saturating_sub(a)) as f64 / f as f64));
            if c.duration <= 0.0 {
                return Err(Error::invalid(format!("clip {} would be shorter than a frame at {f} fps", c.id)));
            }
        }
    }
    Ok(format!("{}x{} at {} fps", tl.width, tl.height, tl.fps))
}

fn track_name(n: &str) -> Result<String> {
    let n: String = n.trim().chars().take(40).collect();
    if n.is_empty() { Err(Error::invalid("a track's name can't be empty")) } else { Ok(n) }
}

pub fn resolved(tl: &Timeline, op: Op) -> Result<Op> {
    let id = |k: &str| handles::clip(tl, k).map(|(t, c)| tl.tracks[t].clips[c].id.clone());
    let ids = |ks: Vec<String>| ks.iter().map(|k| id(k)).collect::<Result<Vec<_>>>();
    Ok(match op {
        Op::UpdateClip { clip, track, start, duration, from, volume, fit, mode, item, ripple } => {
            Op::UpdateClip { clip: id(&clip)?, track, start, duration, from, volume, fit, mode, item, ripple }
        }
        Op::RemoveClip { clip, ripple } => Op::RemoveClip { clip: id(&clip)?, ripple },
        Op::SplitClip { clip, at } => Op::SplitClip { clip: id(&clip)?, at },
        Op::MoveClips { clips, by, to, tracks, mode } => Op::MoveClips { clips: ids(clips)?, by, to, tracks, mode },
        Op::RemoveClips { clips, ripple } => Op::RemoveClips { clips: ids(clips)?, ripple },
        Op::SwapClips { a, b } => Op::SwapClips { a: id(&a)?, b: id(&b)? },
        other => other,
    })
}
