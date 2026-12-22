//! A timeline said plainly: each clip with what it shows, the gaps between
//! clips, and what's wrong, so an assistant can tell what it made without
//! looking at every frame.

use super::history::Revision;
use crate::app::views::out::TimelineOut;
use crate::board::timeline::{Clip, ClipFit, Timeline, TrackKind, item_name, secs};
use crate::board::{Board, Item, Kind};
use serde::Serialize;
use utoipa::ToSchema;

/// Clips said on one track in a summary, at most (the first ones and the last few).
const SAID: usize = 40;

/// A timeline, with its clips worked out.
#[derive(Serialize, ToSchema, Clone)]
pub struct TimelineView {
    /// The timeline's item id.
    pub id: String,
    pub name: String,
    /// Id of the page it's on.
    pub page: String,
    pub timeline: TimelineOut,
    /// Every clip, with what it shows, top track first.
    pub clips: Vec<ClipView>,
    /// Empty stretches before the end, on video tracks (the background shows there).
    pub gaps: Vec<Gap>,
    /// What won't play as expected, and how to fix it.
    pub warnings: Vec<String>,
    /// All of it in words: each track, top first, a line of its clips in order (with their
    /// places, `#1`…, and the gaps), cut short on a very long timeline.
    pub summary: String,
    /// What changed since the revision asked for (`since`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<Since>,
}

/// What changed since a revision.
#[derive(Serialize, ToSchema, Clone)]
pub struct Since {
    /// The revision it's compared with.
    pub rev: u64,
    /// What's different now, a line a change (clips moved, trimmed, added, removed; tracks changed).
    pub changes: Vec<String>,
    /// Each revision since, with what its edits did.
    pub edits: Vec<Revision>,
}

#[derive(Serialize, ToSchema, Clone)]
pub struct ClipView {
    pub id: String,
    /// The track's id and name.
    pub track: String,
    pub track_name: String,
    /// Its place on its track: 1 is the first (say it as `V1#1`).
    pub n: usize,
    /// Its item: id, kind and name (caption, or file name).
    pub item: String,
    pub kind: Option<Kind>,
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub from: f64,
    /// Its item isn't on the board any more.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub missing: bool,
}

#[derive(Serialize, ToSchema, Clone)]
pub struct Gap {
    pub track: String,
    pub start: f64,
    pub end: f64,
}

pub fn view(b: &Board, item: &Item, tl: Timeline) -> TimelineView {
    let mut clips = vec![];
    let mut warnings = vec![];
    for t in &tl.tracks {
        for (n, c) in t.clips.iter().enumerate() {
            let it = b.clip_item(&c.item, &c.file);
            if it.is_none() {
                warnings.push(format!("clip {} on {}: its item {} isn't on the board any more (remove it, or update_clip it with another item)", c.id, t.name, c.item));
            }
            clips.push(ClipView {
                id: c.id.clone(), track: t.id.clone(), track_name: t.name.clone(), n: n + 1, item: c.item.clone(),
                kind: it.map(|i| i.kind), name: it.map(|i| name_of(b, i)).unwrap_or_default(),
                start: c.start, end: round(c.end()), from: c.from, missing: it.is_none(),
            });
        }
    }
    let gaps = gaps_of(&tl);
    if tl.duration() == 0.0 {
        warnings.push("it's empty: add clips with add_clip".into());
    } else if !tl.tracks.iter().any(|t| t.kind == TrackKind::Video && !t.clips.is_empty()) {
        warnings.push("nothing is shown: there are no clips on video tracks".into());
    }
    if tl.tracks.iter().any(|t| t.solo) {
        warnings.push("some tracks are soloed: only those are seen and heard".into());
    }
    warnings.extend(unheard(&tl));
    warnings.extend(black(&tl).iter().map(|(s, e)| black_warning(&tl, *s, *e)));
    warnings.extend(bars(b, &tl));
    let summary = summary(item, &tl, &clips);
    TimelineView {
        id: item.id.clone(), name: item.caption.clone(), page: item.page.clone(),
        timeline: TimelineOut { duration: tl.duration(), timeline: tl },
        clips, gaps, warnings, summary, since: None,
    }
}

/// Where nothing is on a video track before the timeline's end.
fn gaps_of(tl: &Timeline) -> Vec<Gap> {
    let end = tl.duration();
    let mut out = vec![];
    for t in tl.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.clips.is_empty()) {
        let mut at = 0.0;
        for c in &t.clips {
            if c.start > at + 1e-6 {
                out.push(Gap { track: t.id.clone(), start: round(at), end: c.start });
            }
            at = c.end();
        }
        if end > at + 1e-6 {
            out.push(Gap { track: t.id.clone(), start: round(at), end: round(end) });
        }
    }
    out
}

/// Where no video track shows anything (only the background), before the end.
fn black(tl: &Timeline) -> Vec<(f64, f64)> {
    let mut on: Vec<(f64, f64)> = tl.tracks.iter().filter(|t| t.kind == TrackKind::Video && !t.hidden && tl.plays(t))
        .flat_map(|t| t.clips.iter().map(|c| (c.start, c.end()))).collect();
    if on.is_empty() {
        return vec![];
    }
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut out, mut at, half) = (vec![], 0.0, 0.5 / tl.fps as f64);
    for (s, e) in on {
        if s > at + half {
            out.push((round(at), s));
        }
        at = f64::max(at, e);
    }
    if tl.duration() > at + half {
        out.push((round(at), round(tl.duration())));
    }
    out
}

fn black_warning(tl: &Timeline, s: f64, e: f64) -> String {
    let end = tl.duration();
    let fix = match tl.tracks.iter().find(|t| t.kind == TrackKind::Video && t.clips.iter().any(|c| c.start >= e - 1e-6)) {
        Some(t) => format!(": close it with {{\"op\":\"close_gap\",\"track\":\"{}\",\"at\":{}}}, or put something there", t.name, secs((s + e) / 2.0)),
        None if (e - end).abs() < 1e-6 => ": the sound goes on after the last picture (trim it, or put a picture there)".into(),
        None => String::new(),
    };
    format!("black from {} to {} s: nothing is on a video track there{fix}", secs(s), secs(e))
}

/// Tracks with clips that won't be heard or seen as they are.
fn unheard(tl: &Timeline) -> Vec<String> {
    tl.tracks.iter().filter(|t| !t.clips.is_empty()).filter_map(|t| {
        let n = t.clips.len();
        let what = if t.muted { "muted" } else if t.volume == 0.0 { "at volume 0" } else if t.hidden { "hidden" } else { return None };
        let not = if t.hidden && !t.muted && t.volume > 0.0 { "seen" } else { "heard" };
        Some(format!("track {} is {what}: its {n} clip{} {} {not}", t.name, if n == 1 { "" } else { "s" }, if n == 1 { "isn't" } else { "aren't" }))
    }).collect()
}

/// Videos shown whole in a frame of another shape (with bars), said once.
fn bars(b: &Board, tl: &Timeline) -> Option<String> {
    let frame = tl.width as f64 / tl.height as f64;
    let off: Vec<(&Clip, f64)> = tl.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).filter(|c| c.fit == ClipFit::Contain).filter_map(|c| {
        let it = b.clip_item(&c.item, &c.file).filter(|i| i.kind == Kind::Video)?;
        let shape = it.iw? as f64 / it.ih?.max(1) as f64;
        ((shape / frame - 1.0).abs() > 0.1).then_some((c, shape))
    }).collect();
    let (first, shape) = off.first()?;
    let ids: Vec<&str> = off.iter().take(8).map(|(c, _)| c.id.as_str()).collect();
    let more = if off.len() > 8 { format!(" and {} more", off.len() - 8) } else { String::new() };
    let side = if *shape > frame { "above and below" } else { "at the sides" };
    Some(format!("{}{more} {} shown whole in this {}x{} frame, with bars {side}: to fill it, give them fit cover, e.g. {{\"op\":\"update_clip\",\"clip\":\"{}\",\"fit\":\"cover\"}}",
        ids.join(", "), if off.len() == 1 { "is" } else { "are" }, tl.width, tl.height, first.id))
}

fn summary(item: &Item, tl: &Timeline, clips: &[ClipView]) -> String {
    let mut s = format!("Timeline \"{}\" ({}): {}x{}, {} fps, {} s long, revision {}.\nTracks, top first (a clip can be said by its id, its place V1#2, or a moment V1@4.5):\n",
        item.caption, item.id, tl.width, tl.height, tl.fps, secs(tl.duration()), tl.rev);
    for (i, t) in tl.tracks.iter().enumerate() {
        let flags: Vec<&str> = [(t.muted, "muted"), (t.hidden, "hidden"), (t.solo, "solo"), (t.locked, "locked")].iter().filter(|f| f.0).map(|f| f.1).collect();
        let vol = if t.volume != 1.0 { format!(", volume {}", t.volume) } else { String::new() };
        s += &format!("- {} {} ({}{}{}{}), place {i}", t.id, t.name, if t.kind == TrackKind::Video { "video" } else { "audio" }, vol, if flags.is_empty() { "" } else { ", " }, flags.join(", "));
        let on: Vec<&ClipView> = clips.iter().filter(|c| c.track == t.id).collect();
        s += &if on.is_empty() { ": empty\n".to_string() } else { format!(": {}\n", track_line(tl, &on).join("; ")) };
    }
    s
}

/// A track's clips in order, with the gaps between them: all of them, or the first and last
/// ones of a long track.
fn track_line(tl: &Timeline, on: &[&ClipView]) -> Vec<String> {
    let half = 0.5 / tl.fps as f64;
    let mut parts = vec![];
    let mut at = 0.0;
    for (k, c) in on.iter().enumerate() {
        let gap = c.start - at;
        at = c.end;
        if on.len() > SAID && k >= SAID - 5 && k < on.len() - 5 {
            if k == SAID - 5 {
                let last = on[on.len() - 6];
                parts.push(format!("… {} more, #{}–#{} ({}–{} s) …", on.len() - SAID, c.n, last.n, secs(c.start), secs(last.end)));
            }
            continue;
        }
        if gap > half {
            parts.push(format!("gap {}–{} s", secs(c.start - gap), secs(c.start)));
        }
        let kind = c.kind.map_or("missing".to_string(), |k| format!("{k:?}").to_lowercase());
        let from = if c.from > 0.0 { format!(" from {} s in", secs(c.from)) } else { String::new() };
        parts.push(format!("#{} {} {} \"{}\" {}–{} s{}", c.n, c.id, kind, c.name, secs(c.start), secs(c.end), from));
    }
    parts
}

/// What an item is called here: a text by its words, anything else by its caption or file.
fn name_of(b: &Board, it: &Item) -> String {
    if it.kind == Kind::Text {
        let words: String = b.read_text(it).split_whitespace().collect::<Vec<_>>().join(" ");
        let cut: String = words.chars().take(50).collect();
        return if cut.len() < words.len() { cut + "…" } else { cut };
    }
    item_name(it)
}

/// What a clip shows, briefly: its item's kind and name.
pub fn clip_name(b: &Board, c: &Clip) -> String {
    match b.clip_item(&c.item, &c.file) {
        Some(it) => format!("{} \"{}\"", format!("{:?}", it.kind).to_lowercase(), name_of(b, it)),
        None => format!("missing item {}", c.item),
    }
}

/// At most `n` lines, the rest counted.
pub fn bounded(mut lines: Vec<String>, n: usize) -> Vec<String> {
    if lines.len() > n {
        let more = lines.len() - n;
        lines.truncate(n);
        lines.push(format!("… and {more} more"));
    }
    lines
}

fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
