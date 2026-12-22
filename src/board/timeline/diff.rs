//! What changed between two versions of a timeline, said a line a change: which
//! clips moved and by how much, were trimmed, added or removed, which tracks
//! changed. So an edit (or a dry run of one) can be read without comparing.

use super::keys::secs;
use super::model::{Clip, Timeline, Track, TrackKind};

/// What's different in `b` from `a`. `name`: what a clip shows, said briefly.
pub fn changes(a: &Timeline, b: &Timeline, name: &dyn Fn(&Clip) -> String) -> Vec<String> {
    let mut out = vec![];
    if (a.width, a.height) != (b.width, b.height) {
        out.push(format!("size {}x{} → {}x{}", a.width, a.height, b.width, b.height));
    }
    if a.fps != b.fps {
        out.push(format!("frame rate {} → {} fps", a.fps, b.fps));
    }
    if a.background != b.background {
        out.push(format!("background {} → {}", a.background, b.background));
    }
    tracks(a, b, &mut out);
    for t in &b.tracks {
        for c in &t.clips {
            match a.clip(&c.id).map(|(t, k)| (&a.tracks[t], &a.tracks[t].clips[k])) {
                None => out.push(format!("{} added on {} at {}–{} s ({})", c.id, t.name, secs(c.start), secs(c.end()), name(c))),
                Some((was_on, was)) => {
                    if let Some(line) = clip_change(was_on, was, t, c, name) {
                        out.push(line);
                    }
                }
            }
        }
    }
    for t in &a.tracks {
        for c in t.clips.iter().filter(|c| b.clip(&c.id).is_none()) {
            out.push(format!("{} removed (was on {} at {}–{} s)", c.id, t.name, secs(c.start), secs(c.end())));
        }
    }
    out
}

/// A clip's change, if it changed.
fn clip_change(was_on: &Track, was: &Clip, on: &Track, c: &Clip, name: &dyn Fn(&Clip) -> String) -> Option<String> {
    let close = |x: f64, y: f64| (x - y).abs() < 1e-6;
    let mut what = vec![];
    let (moved, longer) = (c.start - was.start, c.duration - was.duration);
    if was_on.id != on.id || !close(moved, 0.0) || !close(longer, 0.0) {
        let mut line = format!("{} {}–{} s → {}{}–{} s", was_on.name, secs(was.start), secs(was.end()),
            if was_on.id != on.id { format!("{} ", on.name) } else { String::new() }, secs(c.start), secs(c.end()));
        let mut why = vec![];
        if !close(moved, 0.0) {
            why.push(format!("{} s {}", secs(moved.abs()), if moved > 0.0 { "later" } else { "earlier" }));
        }
        if !close(longer, 0.0) {
            why.push(format!("{} s {}", secs(longer.abs()), if longer > 0.0 { "longer" } else { "shorter" }));
        }
        if !why.is_empty() {
            line += &format!(" ({})", why.join(", "));
        }
        what.push(line);
    }
    if was.item != c.item {
        what.push(format!("now shows {}", name(c)));
    }
    if !close(was.from, c.from) {
        what.push(format!("from {} → {} s into its source", secs(was.from), secs(c.from)));
    }
    if !close(was.volume, c.volume) {
        what.push(format!("volume {} → {}", was.volume, c.volume));
    }
    if was.fit != c.fit {
        what.push(format!("fit {:?} → {:?}", was.fit, c.fit).to_lowercase());
    }
    (!what.is_empty()).then(|| format!("{}: {}", c.id, what.join("; ")))
}

/// Tracks added, removed, reordered or changed.
fn tracks(a: &Timeline, b: &Timeline, out: &mut Vec<String>) {
    let find = |tl: &Timeline, id: &str| tl.tracks.iter().find(|t| t.id == id).cloned();
    for t in &b.tracks {
        let Some(was) = find(a, &t.id) else {
            out.push(format!("track {} {} ({}) added", t.id, t.name, if t.kind == TrackKind::Video { "video" } else { "audio" }));
            continue;
        };
        let mut what = vec![];
        if was.name != t.name {
            what.push(format!("renamed {} → {}", was.name, t.name));
        }
        for (x, y, on, off) in [(was.muted, t.muted, "muted", "unmuted"), (was.hidden, t.hidden, "hidden", "shown"), (was.solo, t.solo, "soloed", "not soloed"), (was.locked, t.locked, "locked", "unlocked")] {
            if x != y {
                what.push(if y { on } else { off }.to_string());
            }
        }
        if (was.volume - t.volume).abs() > 1e-9 {
            what.push(format!("volume {} → {}", was.volume, t.volume));
        }
        if !what.is_empty() {
            out.push(format!("track {} ({}): {}", t.id, t.name, what.join(", ")));
        }
    }
    for t in a.tracks.iter().filter(|t| find(b, &t.id).is_none()) {
        out.push(format!("track {} {} removed, with its {} clips", t.id, t.name, t.clips.len()));
    }
    let order = |tl: &Timeline| tl.tracks.iter().filter(|t| find(a, &t.id).is_some() && find(b, &t.id).is_some()).map(|t| t.name.clone()).collect::<Vec<_>>();
    if order(a) != order(b) {
        out.push(format!("tracks now, top first: {}", b.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")));
    }
}
