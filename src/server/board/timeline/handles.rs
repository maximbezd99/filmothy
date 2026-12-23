//! How an edit names a clip (`c3`, `V1#2`, `V1#-1`, `V1@12.5`) or a track (`t2`, `V1`, `0`).

use super::model::{Clip, Timeline};
use super::rules::{listed, secs, slack};
use crate::error::{Error, Result};
use serde::{Deserialize, Deserializer};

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

pub fn one<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<String, D::Error> {
    Ok(Key::deserialize(d)?.text())
}

pub fn maybe<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<String>, D::Error> {
    Ok(Option::<Key>::deserialize(d)?.map(Key::text))
}

pub fn many<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<String>, D::Error> {
    Ok(Vec::<Key>::deserialize(d)?.into_iter().map(Key::text).collect())
}

pub fn maybe_many<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<Vec<String>>, D::Error> {
    Ok(Option::<Vec<Key>>::deserialize(d)?.map(|v| v.into_iter().map(Key::text).collect()))
}

/// -> (track, place on it).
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
        return Err(Error::invalid(format!(
            "track {} has {} clip{}: #1 is the first, #-1 the last{}", tr.name, len, if len == 1 { "" } else { "s" }, listed(tl),
        )));
    }
    let by_time = key.rsplit_once('@').and_then(|(t, s)| Some((tl.track(t)?, s.trim().trim_end_matches('s').trim().parse::<f64>().ok()?)));
    if let Some((t, s)) = by_time {
        let eps = slack(tl);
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

fn dist(c: &Clip, s: f64) -> f64 {
    if s < c.start { c.start - s } else { (s - c.end()).max(0.0) }
}
