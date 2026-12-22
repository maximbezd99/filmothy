//! Clips on tracks: whether one fits where it's asked to go, and making room
//! for it (as video editors do: refuse, overwrite what's there, or insert).

use super::model::{Clip, ClipFit, Timeline, TrackKind};
use super::keys::secs;
use super::ops::{level, locked_track, no_clip, unlocked};
use crate::board::Kind;
use crate::error::{Error, Result};
use serde::Deserialize;
use utoipa::ToSchema;

/// What happens when a clip would overlap clips already on its track.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// It's refused, saying what's in the way.
    #[default]
    Fail,
    /// It goes on top: what it covers is cut away (trimmed, split or removed).
    Overwrite,
    /// What's from there on moves later to make room (a clip it lands in is split).
    Insert,
}

/// What a clip shows: its board item, as far as clips care.
#[derive(Clone, Debug)]
pub struct Source {
    pub kind: Kind,
    pub file: String,
    /// Length of a video or sound.
    pub seconds: Option<f64>,
}

/// How long an image or a text is on, unless said.
pub const STILL_SECONDS: f64 = 3.0;

/// Whether things of `kind` go on a track of `track`.
pub fn fits(kind: Kind, track: TrackKind) -> bool {
    matches!((kind, track), (Kind::Image | Kind::Video | Kind::Text, TrackKind::Video) | (Kind::Audio | Kind::Video, TrackKind::Audio))
}

#[allow(clippy::too_many_arguments)]
pub fn add_clip(tl: &mut Timeline, find: &dyn Fn(&str, &str) -> Option<Source>, item: &str, track: Option<&str>, [start, duration, from]: [Option<f64>; 3], volume: Option<f64>, fit: Option<ClipFit>, mode: Option<Mode>) -> Result<String> {
    let src = find(item.trim(), "").ok_or_else(|| Error::invalid(format!("there's no item \"{}\" on the board (find items' ids with search or get_page)", item.trim())))?;
    if src.kind == Kind::Timeline {
        return Err(Error::invalid("a timeline can't be a clip: put its clips on this one, or export it and use the video"));
    }
    let t = match track.map(str::trim) {
        Some(k) if k.eq_ignore_ascii_case("new") && tl.track(k).is_none() => new_track(tl, kind_for(src.kind)),
        Some(k) => unlocked(tl, k)?,
        None => first_track(tl, src.kind),
    };
    let from = from.unwrap_or(0.0);
    // (all of what's left of it: in whole frames, so as not to go past its end)
    let fps = tl.fps as f64;
    let duration = duration.unwrap_or_else(|| src.seconds.map_or(STILL_SECONDS, |s| ((s - from) * fps + 1e-6).floor().max(1.0) / fps));
    let start = start.unwrap_or_else(|| tl.tracks[t].clips.last().map_or(0.0, Clip::end));
    let id = tl.new_id('c');
    let mut clip = Clip { id: id.clone(), item: item.trim().to_string(), file: String::new(), start, duration, from, volume: 1.0, fit: fit.unwrap_or_default() };
    if let Some(v) = volume { clip.volume = level(v)?; }
    check_clip(tl, &mut clip, &src, tl.tracks[t].kind)?;
    let said = format!("added clip {id} on track {} ({}) at {}–{} s", tl.tracks[t].id, tl.tracks[t].name, clip.start, clip.end());
    place(tl, t, clip, mode.unwrap_or_default())?;
    Ok(said)
}

/// What changes of a clip (see `Op::UpdateClip`): `times` are its start, duration and from.
pub struct ClipChange {
    pub track: Option<String>,
    pub times: [Option<f64>; 3],
    pub volume: Option<f64>,
    pub fit: Option<ClipFit>,
    pub mode: Option<Mode>,
    pub item: Option<String>,
    pub ripple: bool,
}

pub fn update_clip(tl: &mut Timeline, find: &dyn Fn(&str, &str) -> Option<Source>, clip: &str, ch: ClipChange) -> Result<String> {
    let (t, c) = tl.clip(clip).ok_or_else(|| no_clip(tl, clip))?;
    if tl.tracks[t].locked {
        return Err(locked_track(&tl.tracks[t]));
    }
    let to = match ch.track.as_deref() { Some(k) => unlocked(tl, k)?, None => t };
    if ch.ripple && to != t {
        return Err(Error::invalid("ripple moves what follows on the clip's own track: leave out track (or ripple)"));
    }
    let mut moved = tl.tracks[t].clips.remove(c);
    let old_end = moved.end();
    let [start, duration, from] = ch.times;
    if let Some(item) = ch.item.as_deref().map(str::trim) {
        let src = find(item, "").ok_or_else(|| Error::invalid(format!("there's no item \"{item}\" on the board (find items with search or get_page)")))?;
        if src.kind == Kind::Timeline {
            return Err(Error::invalid("a timeline can't be a clip: put its clips on this one, or export it and use the video"));
        }
        (moved.item, moved.file, moved.from) = (item.to_string(), String::new(), 0.0);
    }
    if let Some(v) = start { moved.start = v; }
    if let Some(v) = duration { moved.duration = v; }
    if let Some(v) = from { moved.from = v; }
    if let Some(v) = ch.volume { moved.volume = level(v)?; }
    if let Some(v) = ch.fit { moved.fit = v; }
    let src = find(&moved.item, &moved.file).ok_or_else(|| Error::invalid(format!("its item {} isn't on the board any more: remove it, or give item to show another", moved.item)))?;
    check_clip(tl, &mut moved, &src, tl.tracks[to].kind)?;
    let mut said = format!("changed clip {} ({} {}–{} s)", moved.id, tl.tracks[to].name, secs(moved.start), secs(moved.end()));
    if ch.ripple {
        let (by, eps) = (moved.end() - old_end, slack(tl));
        let later = tl.tracks[t].clips.iter_mut().filter(|o| o.start >= old_end - eps).map(|o| o.start = round(o.start + by)).count();
        if later > 0 && by.abs() > eps {
            said += &format!("; the {later} after it moved {} s {}", secs(by.abs()), if by > 0.0 { "later" } else { "earlier" });
        }
    }
    let id = moved.id.clone();
    place(tl, to, moved, ch.mode.unwrap_or_default()).map(|_| said).map_err(|e| Error::new(e.kind, format!("clip {id}: {}", e.msg)))
}

/// The kind of track something of `kind` goes on first.
fn kind_for(kind: Kind) -> TrackKind {
    if kind == Kind::Audio { TrackKind::Audio } else { TrackKind::Video }
}

/// The first unlocked track something of `kind` goes on, added if there's none.
fn first_track(tl: &mut Timeline, kind: Kind) -> usize {
    let want = kind_for(kind);
    match tl.tracks.iter().position(|t| t.kind == want && !t.locked) {
        Some(i) => i,
        None => new_track(tl, want),
    }
}

/// A new track of kind `want`: a video one on top of the others, an audio one under them.
fn new_track(tl: &mut Timeline, want: TrackKind) -> usize {
    let letter = if want == TrackKind::Video { "V" } else { "A" };
    let name = (1..).map(|k| format!("{letter}{k}")).find(|c| tl.track(c).is_none()).unwrap();
    let id = tl.new_id('t');
    let at = if want == TrackKind::Video { 0 } else { tl.tracks.len() };
    tl.tracks.insert(at, super::model::Track { id, kind: want, name, muted: false, hidden: false, solo: false, locked: false, volume: 1.0, clips: vec![] });
    at
}

/// Check a clip against what it shows and the track it goes on, and put its
/// times on the timeline's frames.
pub fn check_clip(tl: &Timeline, clip: &mut Clip, src: &Source, track: TrackKind) -> Result<()> {
    if !fits(src.kind, track) {
        let what = match src.kind { Kind::Image => "an image", Kind::Video => "a video", Kind::Text => "a text", Kind::Audio => "a sound", _ => "that" };
        let goes = if src.kind == Kind::Audio { "an audio track" } else { "a video track" };
        let names: Vec<&str> = tl.tracks.iter().filter(|t| fits(src.kind, t.kind)).map(|t| t.name.as_str()).collect();
        let there = if names.is_empty() { " (leave track out, and one is added)".to_string() } else { format!(" ({})", names.join(", ")) };
        return Err(Error::invalid(format!("{what} can't go on a{} track: put it on {goes}{there}", if track == TrackKind::Video { " video" } else { "n audio" })));
    }
    let frame = 1.0 / tl.fps as f64;
    for (v, what) in [(clip.start, "start"), (clip.duration, "duration"), (clip.from, "from")] {
        if !v.is_finite() || v < 0.0 {
            return Err(Error::invalid(format!("{what} must be 0 or more (seconds)")));
        }
    }
    (clip.start, clip.duration) = (tl.snap(clip.start), tl.snap(clip.duration));
    clip.from = if matches!(src.kind, Kind::Video | Kind::Audio) { (clip.from * 1e6).round() / 1e6 } else { 0.0 };
    // (in frames: times are kept to the microsecond, a frame isn't a whole number of them)
    if (clip.duration / frame).round() < 1.0 {
        return Err(Error::invalid(format!("a clip is at least one frame long ({:.3} s)", frame)));
    }
    if let Some(len) = src.seconds.filter(|_| matches!(src.kind, Kind::Video | Kind::Audio)) {
        if clip.from >= len - frame / 2.0 {
            return Err(Error::invalid(format!("it's only {len:.3} s long, so from must be under that")));
        }
        if clip.from + clip.duration > len + frame / 2.0 {
            return Err(Error::invalid(format!("it's only {len:.3} s long: from + duration can be at most {len:.3} (asked for {:.3} + {:.3})", clip.from, clip.duration)));
        }
    }
    clip.file = src.file.clone();
    Ok(())
}

/// How far apart two times may be and still be the same moment: times are on
/// frames, but kept to the microsecond, so sums of them are a little off.
pub fn slack(tl: &Timeline) -> f64 {
    0.25 / tl.fps as f64
}

/// Put a clip on track `t`, making room as `mode` says.
pub fn place(tl: &mut Timeline, t: usize, clip: Clip, mode: Mode) -> Result<()> {
    let id = clip.id.clone();
    place_besides(tl, t, clip, mode, &[&id])
}

/// The same, while the clips `placing` are off their tracks (being placed too): new ids aren't theirs.
pub fn place_besides(tl: &mut Timeline, t: usize, clip: Clip, mode: Mode, placing: &[&str]) -> Result<()> {
    let eps = slack(tl);
    let track = &mut tl.tracks[t];
    let (s, e) = (clip.start, clip.end());
    let hit: Vec<&Clip> = track.clips.iter().filter(|o| o.start < e - eps && o.end() > s + eps).collect();
    match mode {
        Mode::Fail if !hit.is_empty() => {
            let what: Vec<String> = hit.iter().map(|o| format!("{} ({}–{} s)", o.id, secs(o.start), secs(o.end()))).collect();
            let free = track.clips.last().map_or(0.0, Clip::end);
            return Err(Error::invalid(format!(
                "it would overlap {} on track {} ({}): start it elsewhere (the track is free from {} s), or give mode \"overwrite\" (cut away what it covers) or \"insert\" (move what follows later)",
                what.join(", "), track.name, track.id, secs(free))));
        }
        Mode::Fail => {}
        Mode::Overwrite => overwrite(tl, t, s, e, placing),
        Mode::Insert => insert(tl, t, s, e - s, placing),
    }
    let clips = &mut tl.tracks[t].clips;
    let at = clips.partition_point(|o| o.start < clip.start);
    clips.insert(at, clip);
    Ok(())
}

/// Cut away whatever's between `s` and `e` on track `t` (new ids aren't `placing`).
fn overwrite(tl: &mut Timeline, t: usize, s: f64, e: f64, placing: &[&str]) {
    let eps = slack(tl);
    let mut next = tl.new_id_besides('c', placing);
    let mut kept = vec![];
    for o in std::mem::take(&mut tl.tracks[t].clips) {
        if o.end() <= s + eps || o.start >= e - eps {
            kept.push(o);
            continue;
        }
        if o.start < s - eps {
            kept.push(Clip { duration: tl.snap(s - o.start), ..o.clone() });
        }
        if o.end() > e + eps {
            let cut = e - o.start;
            let id = if o.start < s - eps { let b = bump(&next); std::mem::replace(&mut next, b) } else { o.id.clone() };
            kept.push(Clip { id, start: e, from: round(o.from + cut), duration: tl.snap(o.end() - e), ..o });
        }
    }
    tl.tracks[t].clips = kept;
}

/// Move everything from `s` on, on track `t`, `by` seconds later (a clip that
/// spans `s` is split there first; new ids aren't `placing`).
fn insert(tl: &mut Timeline, t: usize, s: f64, by: f64, placing: &[&str]) {
    let eps = slack(tl);
    if let Some(o) = tl.tracks[t].clips.iter().find(|o| o.start < s - eps && o.end() > s + eps).map(|o| o.id.clone()) {
        let _ = split_besides(tl, &o, s, placing);
    }
    for o in tl.tracks[t].clips.iter_mut().filter(|o| o.start >= s - eps) {
        o.start = round(o.start + by);
    }
}

/// Cut a clip in two at `at` (time on the timeline).
pub fn split(tl: &mut Timeline, clip: &str, at: f64) -> Result<String> {
    split_besides(tl, clip, at, &[])
}

fn split_besides(tl: &mut Timeline, clip: &str, at: f64, placing: &[&str]) -> Result<String> {
    let (t, c) = tl.clip(clip).ok_or_else(|| no_clip(tl, clip))?;
    if tl.tracks[t].locked {
        return Err(locked_track(&tl.tracks[t]));
    }
    let (at, eps) = (tl.snap(at), slack(tl));
    let o = tl.tracks[t].clips[c].clone();
    if at <= o.start + eps || at >= o.end() - eps {
        let tr = &tl.tracks[t];
        let there = match tr.clips.iter().find(|x| x.start < at - eps && x.end() > at + eps) {
            Some(x) => format!(": at {} s {} has clip {} ({}–{} s), say it as {}@{}", secs(at), tr.name, x.id, secs(x.start), secs(x.end()), tr.name, secs(at)),
            None => format!(": nothing is on {} at {} s", tr.name, secs(at)),
        };
        return Err(Error::invalid(format!("{} s isn't inside clip {} ({}–{} s){there}", secs(at), o.id, secs(o.start), secs(o.end()))));
    }
    let id = tl.new_id_besides('c', placing);
    let second = Clip { id: id.clone(), start: at, duration: tl.snap(o.end() - at), from: round(o.from + (at - o.start)), ..o.clone() };
    tl.tracks[t].clips[c].duration = tl.snap(at - o.start);
    tl.tracks[t].clips.insert(c + 1, second);
    Ok(format!("split clip {} at {at} s: the second part is {id}", o.id))
}

fn bump(id: &str) -> String {
    let n: u64 = id[1..].parse().unwrap_or(0);
    format!("c{}", n + 1)
}

fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
