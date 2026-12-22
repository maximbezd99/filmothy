//! Edits of many clips at once, as editors make them: several clips moved together,
//! everything from a moment on moved later or earlier (making room, or closing it),
//! several clips removed, a gap closed. Each is checked whole: it's made only if
//! every clip it moves ends up somewhere it fits, and if not, it says how far it
//! could go.

use super::keys::secs;
use super::model::{Clip, Timeline};
use super::ops::{locked_track, no_clip, track_of};
use super::place::{Mode, Source, check_clip, place_besides, slack};
use crate::error::{Error, Result};
use std::collections::HashSet;

fn later_or_earlier(by: f64) -> &'static str {
    if by > 0.0 { "later" } else { "earlier" }
}

/// Move clips `ids` together by `by` seconds (or so that the first starts at `to`), and
/// `tracks` tracks down (up if negative).
pub fn move_clips(tl: &mut Timeline, ids: &[String], (by, to): (Option<f64>, Option<f64>), tracks: i64, mode: Mode) -> Result<String> {
    if ids.is_empty() {
        return Err(Error::invalid("give the clips to move (their ids, in clips)"));
    }
    let earliest = ids.iter().filter_map(|id| tl.clip(id)).map(|(t, c)| tl.tracks[t].clips[c].start).fold(f64::INFINITY, f64::min);
    let by = match (by, to) {
        (Some(by), None) => by,
        (None, Some(to)) if to.is_finite() && to >= 0.0 => to - earliest.min(f64::MAX),
        (None, None) if tracks != 0 => 0.0,
        (Some(_), Some(_)) => return Err(Error::invalid("give by (how far) or to (where the first of them starts), not both")),
        _ => return Err(Error::invalid("give by (seconds: positive moves them later, negative earlier) or to (where the first of them is to start, 0 or more)")),
    };
    if !by.is_finite() {
        return Err(Error::invalid("by is seconds: positive moves them later, negative earlier"));
    }
    if mode == Mode::Insert {
        return Err(Error::invalid("insert isn't for moving several clips: use mode fail or overwrite, or the shift edit to make room"));
    }
    let by = tl.snap(by);
    // (which clips, from which track to which)
    let mut seen = HashSet::new();
    let mut moving: Vec<(usize, usize)> = vec![];
    for id in ids {
        let (t, _) = tl.clip(id).ok_or_else(|| no_clip(tl, id))?;
        if !seen.insert(id.trim().to_string()) {
            continue;
        }
        if tl.tracks[t].locked {
            return Err(locked_track(&tl.tracks[t]));
        }
        let to = t as i64 + tracks;
        let Some(dest) = usize::try_from(to).ok().filter(|&d| d < tl.tracks.len()) else {
            return Err(Error::invalid(format!("clip {} is on track {} (place {t}): {tracks:+} tracks from there isn't a track", id.trim(), tl.tracks[t].id)));
        };
        if tl.tracks[dest].kind != tl.tracks[t].kind {
            return Err(Error::invalid(format!("clip {} can't go from a {:?} track to track {} ({}), a {:?} one", id.trim(), tl.tracks[t].kind, tl.tracks[dest].id, tl.tracks[dest].name, tl.tracks[dest].kind).to_lowercase()));
        }
        if tl.tracks[dest].locked {
            return Err(locked_track(&tl.tracks[dest]));
        }
        moving.push((t, dest));
    }
    if earliest + by < -slack(tl) {
        return Err(Error::invalid(format!("the first of them would start before 0: they can move at most {} s earlier", secs(earliest))));
    }
    if mode == Mode::Fail && tracks == 0 && let Some(room) = blocked(tl, &seen, by) {
        return Err(Error::invalid(room));
    }
    // (off their tracks, all of them; then each put where it goes)
    let lifted: Vec<(usize, Clip)> = lift(tl, &seen, &moving);
    let placing: Vec<&str> = seen.iter().map(String::as_str).collect();
    let n = lifted.len();
    for (dest, mut c) in lifted {
        c.start = round(c.start + by);
        place_besides(tl, dest, c, mode, &placing).map_err(no_insert)?;
    }
    let how = if tracks == 0 { String::new() } else { format!(", {} track{} {}", tracks.abs(), if tracks.abs() == 1 { "" } else { "s" }, if tracks > 0 { "down" } else { "up" }) };
    Ok(format!("moved {n} clip{} {} s {}{how}", if n == 1 { "" } else { "s" }, secs(by.abs()), later_or_earlier(by)))
}

/// A refusal to place a clip, said for this edit (insert isn't one of its modes).
fn no_insert(e: Error) -> Error {
    Error::new(e.kind, e.msg.replace(
        "give mode \"overwrite\" (cut away what it covers) or \"insert\" (move what follows later)",
        "give mode \"overwrite\" (cut away what it covers), or make room first with the shift edit"))
}

/// Take clips `ids` off their tracks. -> each, with the track it goes to.
fn lift(tl: &mut Timeline, ids: &HashSet<String>, moving: &[(usize, usize)]) -> Vec<(usize, Clip)> {
    let dest_of = |from: usize| moving.iter().find(|(t, _)| *t == from).map_or(from, |(_, d)| *d);
    let mut out = vec![];
    for t in 0..tl.tracks.len() {
        let (go, stay): (Vec<Clip>, Vec<Clip>) = std::mem::take(&mut tl.tracks[t].clips).into_iter().partition(|c| ids.contains(&c.id));
        tl.tracks[t].clips = stay;
        out.extend(go.into_iter().map(|c| (dest_of(t), c)));
    }
    out
}

/// Whether clips `ids`, moved `by` along their tracks, would run into clips that stay: what's in
/// the way, and how far they could go.
fn blocked(tl: &Timeline, ids: &HashSet<String>, by: f64) -> Option<String> {
    let eps = slack(tl);
    let mut room = f64::INFINITY;
    let mut hit = vec![];
    for track in &tl.tracks {
        let stays: Vec<&Clip> = track.clips.iter().filter(|c| !ids.contains(&c.id)).collect();
        for c in track.clips.iter().filter(|c| ids.contains(&c.id)) {
            let (s, e) = (c.start + by, c.end() + by);
            if let Some(o) = stays.iter().find(|o| o.start < e - eps && o.end() > s + eps) {
                hit.push(format!("{} on {}", o.id, track.name));
            }
            // (the free stretch beside it, the way it moves)
            let free = if by > 0.0 {
                stays.iter().filter(|o| o.start >= c.end() - eps).map(|o| o.start - c.end()).fold(f64::INFINITY, f64::min)
            } else {
                stays.iter().filter(|o| o.end() <= c.start + eps).map(|o| c.start - o.end()).fold(c.start, f64::min)
            };
            room = room.min(free.max(0.0));
        }
    }
    (!hit.is_empty()).then(|| format!(
        "they'd run into {}: they can move at most {} s {} (or give mode \"overwrite\" to cut away what they cover; or to move what follows too, use shift)",
        hit.join(", "), secs(room), later_or_earlier(by)))
}

/// Move everything that starts at or after `at` by `by` seconds, on `tracks` (by default every
/// unlocked one).
pub fn shift(tl: &mut Timeline, at: f64, by: f64, tracks: Option<&[String]>) -> Result<String> {
    if !at.is_finite() || at < 0.0 || !by.is_finite() {
        return Err(Error::invalid("at is a time (seconds, 0 or more); by is seconds: positive moves later, negative earlier"));
    }
    let (at, by, eps) = (tl.snap(at), tl.snap(by), slack(tl));
    let which: Vec<usize> = match tracks {
        Some(keys) => {
            let mut v = vec![];
            for k in keys {
                let i = track_of(tl, k)?;
                if tl.tracks[i].locked {
                    return Err(locked_track(&tl.tracks[i]));
                }
                v.push(i);
            }
            v
        }
        None => (0..tl.tracks.len()).filter(|&i| !tl.tracks[i].locked).collect(),
    };
    // (moved earlier, each track's clips must still clear what stays before them, and 0)
    if by < 0.0 {
        for &i in &which {
            let t = &tl.tracks[i];
            let Some(first) = t.clips.iter().find(|c| c.start >= at - eps) else { continue };
            let stays_end = t.clips.iter().filter(|c| c.start < at - eps).map(Clip::end).fold(0.0, f64::max);
            let room = first.start - stays_end;
            if first.start + by < stays_end - eps {
                let what = t.clips.iter().rfind(|c| c.start < at - eps).map_or("the start".to_string(), |c| format!("clip {}", c.id));
                return Err(Error::invalid(format!(
                    "on track {} ({}) there's only {} s free between {what} and clip {}: move at most {} s earlier there (or give tracks to leave it out)",
                    t.id, t.name, secs(room), first.id, secs(room))));
            }
        }
    }
    let mut n = 0;
    let mut on = vec![];
    for &i in &which {
        let t = &mut tl.tracks[i];
        let k = t.clips.iter_mut().filter(|c| c.start >= at - eps).map(|c| c.start = round(c.start + by)).count();
        if k > 0 {
            on.push(t.name.clone());
        }
        n += k;
    }
    let skipped: Vec<String> = tl.tracks.iter().enumerate().filter(|(i, t)| !which.contains(i) && t.locked).map(|(_, t)| t.name.clone()).collect();
    let mut said = if n == 0 {
        format!("nothing starts at or after {} s: nothing moved", secs(at))
    } else {
        format!("moved {n} clip{} from {} s on, {} s {} (on {})", if n == 1 { "" } else { "s" }, secs(at), secs(by.abs()), later_or_earlier(by), on.join(", "))
    };
    if !skipped.is_empty() && tracks.is_none() {
        said += &format!("; locked, left as they are: {}", skipped.join(", "));
    }
    Ok(said)
}

/// Remove clips `ids`; `ripple`: on each track, what follows each moves back over its gap.
pub fn remove_clips(tl: &mut Timeline, ids: &[String], ripple: bool) -> Result<String> {
    if ids.is_empty() {
        return Err(Error::invalid("give the clips to remove (their ids, in clips)"));
    }
    let mut gone: HashSet<String> = HashSet::new();
    for id in ids {
        let (t, _) = tl.clip(id).ok_or_else(|| no_clip(tl, id))?;
        if tl.tracks[t].locked {
            return Err(locked_track(&tl.tracks[t]));
        }
        gone.insert(id.trim().to_string());
    }
    for track in &mut tl.tracks {
        // (the last first: each gap closed moves only what's after it)
        let mut removed: Vec<Clip> = track.clips.iter().filter(|c| gone.contains(&c.id)).cloned().collect();
        track.clips.retain(|c| !gone.contains(&c.id));
        if !ripple {
            continue;
        }
        removed.sort_by(|a, b| b.start.total_cmp(&a.start));
        for r in removed {
            for c in track.clips.iter_mut().filter(|c| c.start >= r.start) {
                c.start = round((c.start - r.duration).max(0.0));
            }
        }
    }
    Ok(format!("removed {} clip{}{}", gone.len(), if gone.len() == 1 { "" } else { "s" }, if ripple { ", closing the gaps" } else { "" }))
}

/// Close the gap at `at` on `track`: what's after it moves back (on every unlocked track, if `all`).
pub fn close_gap(tl: &mut Timeline, track: &str, at: f64, all: bool) -> Result<String> {
    let i = track_of(tl, track)?;
    let eps = slack(tl);
    let t = &tl.tracks[i];
    if let Some(c) = t.clips.iter().find(|c| c.start < at - eps && c.end() > at + eps) {
        return Err(Error::invalid(format!("at {} s track {} has clip {} ({}–{} s), not a gap{}", secs(at), t.name, c.id, secs(c.start), secs(c.end()), gaps_on(t, eps))));
    }
    let before = t.clips.iter().filter(|c| c.end() <= at + eps).map(Clip::end).fold(0.0, f64::max);
    let Some(next) = t.clips.iter().find(|c| c.start >= at - eps) else {
        return Err(Error::invalid(format!("nothing comes after {} s on track {}: there's no gap to close{}", secs(at), t.name, gaps_on(t, eps))));
    };
    let gap = next.start - before;
    if gap <= eps {
        return Err(Error::invalid(format!("there's no gap at {} s on track {}{}", secs(at), t.name, gaps_on(t, eps))));
    }
    let only = [t.id.clone()];
    let said = shift(tl, next.start, -gap, if all { None } else { Some(&only) })?;
    Ok(format!("closed the {} s gap on {}: {said}", secs(gap), tl.tracks[i].name))
}

/// A track's gaps, said for an error: where they are (any of them can be closed), or that there are none.
fn gaps_on(t: &super::model::Track, eps: f64) -> String {
    let mut at = 0.0;
    let mut gaps = vec![];
    for c in &t.clips {
        if c.start > at + eps {
            gaps.push(format!("{}–{} s", secs(at), secs(c.start)));
        }
        at = c.end();
    }
    if gaps.is_empty() { format!(" ({} has no gaps)", t.name) } else { format!(" (the gaps on {} are at {})", t.name, gaps.join(", ")) }
}

/// Clips `a` and `b` trade places (see `Op::SwapClips`).
pub fn swap(tl: &mut Timeline, a: &str, b: &str, find: &dyn Fn(&str, &str) -> Option<Source>) -> Result<String> {
    let (Some((ta, ca)), Some((tb, cb))) = (tl.clip(a), tl.clip(b)) else { return Err(no_clip(tl, if tl.clip(a).is_none() { a } else { b })) };
    if a.trim() == b.trim() {
        return Err(Error::invalid("give two different clips to swap"));
    }
    for t in [ta, tb] {
        if tl.tracks[t].locked {
            return Err(locked_track(&tl.tracks[t]));
        }
    }
    if ta != tb {
        return swap_tracks(tl, (ta, ca), (tb, cb), find);
    }
    let (first, second) = if ca < cb { (ca, cb) } else { (cb, ca) };
    let clips = &mut tl.tracks[ta].clips;
    let (x, y) = (clips[first].clone(), clips[second].clone());
    let shift = y.duration - x.duration;
    // (the later one where the earlier began; what's between moves by the difference; the earlier one last)
    clips[second].start = x.start;
    for o in &mut clips[first + 1..second] {
        o.start = round(o.start + shift);
    }
    clips[first].start = round(y.end() - x.duration);
    clips.sort_by(|p, q| p.start.total_cmp(&q.start));
    Ok(format!("swapped clips {} and {} on {}: {} is now at {}–{} s, {} at {}–{} s", x.id, y.id, tl.tracks[ta].name,
        y.id, secs(x.start), secs(x.start + y.duration), x.id, secs(y.end() - x.duration), secs(y.end())))
}

/// Clips on two tracks trade places: each goes to the other's track, starting where it started.
fn swap_tracks(tl: &mut Timeline, (ta, ca): (usize, usize), (tb, cb): (usize, usize), find: &dyn Fn(&str, &str) -> Option<Source>) -> Result<String> {
    let mut x = tl.tracks[ta].clips.remove(ca);
    let mut y = tl.tracks[tb].clips.remove(cb);
    (x.start, y.start) = (y.start, x.start);
    for (c, t) in [(&mut x, tb), (&mut y, ta)] {
        let src = find(&c.item, &c.file).ok_or_else(|| Error::invalid(format!("clip {}'s item isn't on the board any more", c.id)))?;
        check_clip(tl, c, &src, tl.tracks[t].kind).map_err(|e| Error::new(e.kind, format!("clip {}: {}", c.id, e.msg)))?;
    }
    let said = format!("swapped clips {} ({}) and {} ({})", x.id, tl.tracks[tb].name, y.id, tl.tracks[ta].name);
    let names = [x.id.clone(), y.id.clone()];
    let placing: Vec<&str> = names.iter().map(String::as_str).collect();
    for (c, t) in [(x, tb), (y, ta)] {
        let (id, on) = (c.id.clone(), tl.tracks[t].name.clone());
        place_besides(tl, t, c, Mode::Fail, &placing).map_err(|e| Error::new(e.kind, format!(
            "clip {id} doesn't fit on {on} where the other was ({}): swap clips of the same length there, or move each with update_clip (and its mode)",
            e.msg.split(':').next().unwrap_or_default())))?;
    }
    Ok(said)
}

fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
