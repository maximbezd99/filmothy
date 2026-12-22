//! Saying which clip or track an edit means, as an assistant would. A track: its id
//! (`t2`), its name (`V1`, `Music`), or its place (`0` is the top). A clip: its id
//! (`c3`), its place on its track (`V1#2` is the second, `V1#-1` the last), or the one
//! on a track at a moment (`V1@12.5`, on at 12.5 s). What's not there is said along
//! with what is.

use super::model::Timeline;
use super::ops::Op;
use crate::error::{Error, Result};
use serde::{Deserialize, Deserializer};

/// A key given as text or as a number (a track's place).
#[derive(Deserialize)]
#[serde(untagged)]
enum Key {
    Text(String),
    Number(i64),
}

impl Key {
    fn text(self) -> String {
        match self {
            Key::Text(s) => s,
            Key::Number(n) => n.to_string(),
        }
    }
}

/// A track (or clip) key, as text or a number.
pub fn one<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    Ok(Key::deserialize(d)?.text())
}

/// The same, if it's given.
pub fn maybe<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(Option::<Key>::deserialize(d)?.map(Key::text))
}

/// Several of them.
pub fn many<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    Ok(Vec::<Key>::deserialize(d)?.into_iter().map(Key::text).collect())
}

/// Several, if they're given.
pub fn maybe_many<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<String>>, D::Error> {
    Ok(Option::<Vec<Key>>::deserialize(d)?.map(|v| v.into_iter().map(Key::text).collect()))
}

/// The clip `key` names: (track, place on it).
pub fn clip(tl: &Timeline, key: &str) -> Result<(usize, usize)> {
    let key = key.trim();
    if let Some(at) = tl.clip(key) {
        return Ok(at);
    }
    let by_place = key.rsplit_once('#').and_then(|(t, n)| Some((tl.track(t)?, n.trim().parse::<i64>().ok()?)));
    if let Some((t, n)) = by_place {
        let len = tl.tracks[t].clips.len() as i64;
        let k = if n < 0 { len + n } else { n - 1 };
        if (0..len).contains(&k) {
            return Ok((t, k as usize));
        }
        let tr = &tl.tracks[t];
        return Err(Error::invalid(format!("track {} has {} clip{}: #1 is the first, #-1 the last{}", tr.name, len, if len == 1 { "" } else { "s" }, listed(tl))));
    }
    let by_time = key.rsplit_once('@').and_then(|(t, s)| Some((tl.track(t)?, s.trim().trim_end_matches('s').trim().parse::<f64>().ok()?)));
    if let Some((t, s)) = by_time {
        let eps = super::place::slack(tl);
        let tr = &tl.tracks[t];
        if let Some(c) = tr.clips.iter().position(|c| c.start <= s + eps && c.end() > s + eps) {
            return Ok((t, c));
        }
        let near = tr.clips.iter().min_by(|a, b| dist(a, s).total_cmp(&dist(b, s)))
            .map_or(String::new(), |c| format!(" (the nearest is {}, {}–{} s)", c.id, secs(c.start), secs(c.end())));
        return Err(Error::invalid(format!("nothing is on track {} at {} s{near}{}", tr.name, secs(s), listed(tl))));
    }
    Err(Error::invalid(format!("there's no clip \"{key}\"{}", listed(tl))))
}

/// How far a moment is from a clip.
fn dist(c: &super::model::Clip, s: f64) -> f64 {
    if s < c.start { c.start - s } else { (s - c.end()).max(0.0) }
}

/// The clips there are, briefly (a few on each track), and the other ways to say one.
pub fn listed(tl: &Timeline) -> String {
    let tracks: Vec<String> = tl.tracks.iter().map(|t| {
        let ids: Vec<&str> = t.clips.iter().take(8).map(|c| c.id.as_str()).collect();
        let more = if t.clips.len() > 8 { format!(" … {} more", t.clips.len() - 8) } else { String::new() };
        if ids.is_empty() { format!("{} ({}): none", t.name, t.id) } else { format!("{} ({}): {}{more}", t.name, t.id, ids.join(" ")) }
    }).collect();
    let eg = tl.tracks.iter().find(|t| !t.clips.is_empty()).map_or("V1".to_string(), |t| t.name.clone());
    format!(". The clips are: {}. A clip can also be said by its place on its track ({eg}#1 is the first, {eg}#-1 the last) or by a moment ({eg}@2.5 is the one on at 2.5 s)", tracks.join("; "))
}

/// The same edit, its clips named by their ids.
pub fn resolved(tl: &Timeline, op: Op) -> Result<Op> {
    let id = |k: &str| clip(tl, k).map(|(t, c)| tl.tracks[t].clips[c].id.clone());
    let ids = |ks: Vec<String>| ks.iter().map(|k| id(k)).collect::<Result<Vec<_>>>();
    Ok(match op {
        Op::UpdateClip { clip, track, start, duration, from, volume, fit, mode, item, ripple } => Op::UpdateClip { clip: id(&clip)?, track, start, duration, from, volume, fit, mode, item, ripple },
        Op::RemoveClip { clip, ripple } => Op::RemoveClip { clip: id(&clip)?, ripple },
        Op::SplitClip { clip, at } => Op::SplitClip { clip: id(&clip)?, at },
        Op::MoveClips { clips, by, to, tracks, mode } => Op::MoveClips { clips: ids(clips)?, by, to, tracks, mode },
        Op::RemoveClips { clips, ripple } => Op::RemoveClips { clips: ids(clips)?, ripple },
        Op::SwapClips { a, b } => Op::SwapClips { a: id(&a)?, b: id(&b)? },
        other => other,
    })
}

/// Seconds, said briefly (to the millisecond, without trailing zeros).
pub fn secs(v: f64) -> String {
    let s = format!("{:.3}", (v * 1000.0).round() / 1000.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}
