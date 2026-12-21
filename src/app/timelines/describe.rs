//! A timeline said plainly: each clip with what it shows, the gaps between
//! clips, and what's wrong, so an assistant can tell what it made without
//! looking at every frame.

use crate::app::views::out::TimelineOut;
use crate::board::timeline::{Timeline, TrackKind, item_name};
use crate::board::{Board, Item, Kind};
use serde::Serialize;
use utoipa::ToSchema;

/// A timeline, with its clips worked out.
#[derive(Serialize, ToSchema)]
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
    /// What won't play as expected.
    pub warnings: Vec<String>,
    /// All of it in words.
    pub summary: String,
}

#[derive(Serialize, ToSchema)]
pub struct ClipView {
    pub id: String,
    /// The track's id and name.
    pub track: String,
    pub track_name: String,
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

#[derive(Serialize, ToSchema)]
pub struct Gap {
    pub track: String,
    pub start: f64,
    pub end: f64,
}

pub fn view(b: &Board, item: &Item, tl: Timeline) -> TimelineView {
    let mut clips = vec![];
    let mut warnings = vec![];
    for t in &tl.tracks {
        for c in &t.clips {
            let it = b.clip_item(&c.item, &c.file);
            if it.is_none() {
                warnings.push(format!("clip {} on {}: its item {} isn't on the board any more", c.id, t.name, c.item));
            }
            clips.push(ClipView {
                id: c.id.clone(), track: t.id.clone(), track_name: t.name.clone(), item: c.item.clone(),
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
    let summary = summary(item, &tl, &clips, &gaps);
    TimelineView {
        id: item.id.clone(), name: item.caption.clone(), page: item.page.clone(),
        timeline: TimelineOut { duration: tl.duration(), timeline: tl },
        clips, gaps, warnings, summary,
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

fn summary(item: &Item, tl: &Timeline, clips: &[ClipView], gaps: &[Gap]) -> String {
    let mut s = format!("Timeline \"{}\" ({}): {}x{}, {} fps, {:.2} s long, revision {}.\nTracks, top first:\n",
        item.caption, item.id, tl.width, tl.height, tl.fps, tl.duration(), tl.rev);
    for t in &tl.tracks {
        let flags: Vec<&str> = [(t.muted, "muted"), (t.hidden, "hidden"), (t.solo, "solo"), (t.locked, "locked")].iter().filter(|f| f.0).map(|f| f.1).collect();
        let vol = if t.volume != 1.0 { format!(", volume {}", t.volume) } else { String::new() };
        s += &format!("- {} {} ({}{}{}{})", t.id, t.name, if t.kind == TrackKind::Video { "video" } else { "audio" }, vol, if flags.is_empty() { "" } else { ", " }, flags.join(", "));
        let on: Vec<String> = clips.iter().filter(|c| c.track == t.id).map(|c| {
            let kind = c.kind.map_or("missing".to_string(), |k| format!("{k:?}").to_lowercase());
            let from = if c.from > 0.0 { format!(" from {} s in", c.from) } else { String::new() };
            format!("{} {} \"{}\" {}–{} s{}", c.id, kind, c.name, c.start, c.end, from)
        }).collect();
        s += &if on.is_empty() { ": empty\n".to_string() } else { format!(": {}\n", on.join("; ")) };
    }
    if !gaps.is_empty() {
        let g: Vec<String> = gaps.iter().map(|g| format!("{} {}–{} s", g.track, g.start, g.end)).collect();
        s += &format!("Gaps on video tracks (the tracks below, or the background, show there): {}\n", g.join(", "));
    }
    s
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

fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}
