use super::model::{Timeline, Track, TrackKind};
use crate::error::{Error, Result};

/// Times closer than this are the same moment: kept to the microsecond, sums of them are a little off.
pub fn slack(tl: &Timeline) -> f64 {
    0.25 / tl.fps as f64
}

pub fn size(v: u32) -> Result<u32> {
    if !(16..=7680).contains(&v) {
        return Err(Error::invalid("width and height are 16 to 7680 pixels"));
    }
    Ok(v & !1)
}

pub fn color(v: &str) -> Result<String> {
    let v = v.trim().to_ascii_lowercase();
    if v.len() == 7 && v.starts_with('#') && v[1..].chars().all(|c| c.is_ascii_hexdigit()) { Ok(v) } else { Err(Error::invalid("a colour is #rrggbb")) }
}

pub fn level(v: f64) -> Result<f64> {
    if !(0.0..=4.0).contains(&v) {
        return Err(Error::invalid("volume is 0 (silent) to 4; 1 is as it is"));
    }
    Ok((v * 1000.0).round() / 1000.0)
}

pub fn track_of(tl: &Timeline, key: &str) -> Result<usize> {
    tl.track(key).ok_or_else(|| {
        let have: Vec<String> = tl.tracks.iter().enumerate()
            .map(|(i, t)| format!("{} {} ({}, place {i})", t.name, t.id, if t.kind == TrackKind::Video { "video" } else { "audio" }))
            .collect();
        Error::invalid(format!(
            "there's no track \"{}\": there are {} (say one by its name, id or place; add one with add_track)", key.trim(), have.join(", "),
        ))
    })
}

pub fn unlocked(tl: &Timeline, key: &str) -> Result<usize> {
    let i = track_of(tl, key)?;
    if tl.tracks[i].locked { Err(locked_track(&tl.tracks[i])) } else { Ok(i) }
}

pub fn locked_track(t: &Track) -> Error {
    Error::invalid(format!("track {} ({}) is locked: unlock it first", t.id, t.name))
}

pub fn no_clip(tl: &Timeline, id: &str) -> Error {
    Error::invalid(format!("there's no clip \"{}\"{}", id.trim(), listed(tl)))
}

pub fn secs(v: f64) -> String {
    let s = format!("{:.3}", (v * 1000.0).round() / 1000.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

pub fn listed(tl: &Timeline) -> String {
    let tracks: Vec<String> = tl.tracks.iter().map(|t| {
        let ids: Vec<&str> = t.clips.iter().take(8).map(|c| c.id.as_str()).collect();
        let more = if t.clips.len() > 8 { format!(" … {} more", t.clips.len() - 8) } else { String::new() };
        if ids.is_empty() { format!("{} ({}): none", t.name, t.id) } else { format!("{} ({}): {}{more}", t.name, t.id, ids.join(" ")) }
    }).collect();
    let eg = tl.tracks.iter().find(|t| !t.clips.is_empty()).map_or("V1".to_string(), |t| t.name.clone());
    format!(
        ". The clips are: {}. A clip can also be said by its place on its track ({eg}#1 is the first, {eg}#-1 the last) \
         or by a moment ({eg}@2.5 is the one on at 2.5 s)",
        tracks.join("; "),
    )
}
