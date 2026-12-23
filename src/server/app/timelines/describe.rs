use super::history::Revision;
use crate::app::views::out::TimelineOut;
use crate::board::timeline::{Clip, ClipFit, Timeline, TrackKind, item_name, secs};
use crate::board::{Board, Item, Kind};
use serde::Serialize;
use utoipa::ToSchema;

/// Clips of one track in a summary, at most.
const CLIPS_SAID: usize = 40;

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
    /// Its item: id, number, kind and name (caption, or file name).
    pub item: String,
    pub item_n: Option<u32>,
    pub kind: Option<Kind>,
    pub name: String,
    pub start: f64,
    pub end: f64,
    pub from: f64,
    pub volume: f64,
    pub fit: ClipFit,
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
            let trashed = if it.is_none() { b.trash().rev().find(|g| g.was.id == c.item).map(|g| &g.was) } else { None };
            if it.is_none() {
                warnings.push(match trashed {
                    Some(i) => format!("clip {} on {}: its item #{} is in the trash (edit_board: {{\"op\":\"restore\",\"items\":[{}]}} puts it back)",
                        c.id, t.name, i.n, i.n),
                    None => format!("clip {} on {}: its item isn't on the board any more (remove it, or update_clip it with another item)", c.id, t.name),
                });
            }
            clips.push(ClipView {
                id: c.id.clone(), track: t.id.clone(), track_name: t.name.clone(), n: n + 1, item: c.item.clone(), item_n: it.or(trashed).map(|i| i.n),
                kind: it.map(|i| i.kind), name: it.map(|i| name_of(b, i)).or(trashed.map(item_name)).unwrap_or_default(),
                start: c.start, end: round(c.end()), from: c.from, volume: c.volume, fit: c.fit, missing: it.is_none(),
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
    warnings.extend(tracks_left_out(&tl));
    warnings.extend(black(&tl).iter().map(|(s, e)| black_warning(&tl, *s, *e)));
    warnings.extend(bars(b, &tl));
    let summary = summary(item, &tl, &clips, None);
    TimelineView {
        id: item.id.clone(), name: item.caption.clone(), page: item.page.clone(),
        timeline: TimelineOut { duration: tl.duration(), timeline: tl },
        clips, gaps, warnings, summary, since: None,
    }
}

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

/// (start, end) of the stretches where only the background shows.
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

fn tracks_left_out(tl: &Timeline) -> Vec<String> {
    tl.tracks.iter().filter(|t| !t.clips.is_empty()).filter_map(|t| {
        let n = t.clips.len();
        let what = if t.muted { "muted" } else if t.volume == 0.0 { "at volume 0" } else if t.hidden { "hidden" } else { return None };
        let not = if t.hidden && !t.muted && t.volume > 0.0 { "seen" } else { "heard" };
        let (s, is) = if n == 1 { ("", "isn't") } else { ("s", "aren't") };
        Some(format!("track {} is {what}: its {n} clip{s} {is} {not}", t.name))
    }).collect()
}

fn bars(b: &Board, tl: &Timeline) -> Option<String> {
    let frame = tl.width as f64 / tl.height as f64;
    let contained = tl.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).filter(|c| c.fit == ClipFit::Contain);
    let off: Vec<(&Clip, f64)> = contained.filter_map(|c| {
        let it = b.clip_item(&c.item, &c.file).filter(|i| i.kind == Kind::Video)?;
        let shape = it.iw? as f64 / it.ih?.max(1) as f64;
        ((shape / frame - 1.0).abs() > 0.1).then_some((c, shape))
    }).collect();
    let (first, shape) = off.first()?;
    let ids: Vec<&str> = off.iter().take(8).map(|(c, _)| c.id.as_str()).collect();
    let more = if off.len() > 8 { format!(" and {} more", off.len() - 8) } else { String::new() };
    let side = if *shape > frame { "above and below" } else { "at the sides" };
    Some(format!(
        concat!(
            "{}{more} {} shown whole in this {}x{} frame, with bars {side}: to fill it, give them fit cover, ",
            "e.g. {{\"op\":\"update_clip\",\"clip\":\"{}\",\"fit\":\"cover\"}}"
        ),
        ids.join(", "),
        if off.len() == 1 { "is" } else { "are" },
        tl.width,
        tl.height,
        first.id,
        more = more,
        side = side,
    ))
}

/// `part`: only the clips between these seconds.
pub fn summary(item: &Item, tl: &Timeline, clips: &[ClipView], part: Option<(f64, f64)>) -> String {
    let mut s = format!(
        concat!(
            "Timeline \"{}\" ({}): {}x{}, {} fps, {} s long, revision {}{}.\n",
            "Tracks, top first (a clip can be said by its id, its place V1#2, or a moment V1@4.5){}:\n"
        ),
        item.caption,
        format_args!("#{}", item.n),
        tl.width,
        tl.height,
        tl.fps,
        secs(tl.duration()),
        tl.rev,
        if tl.background == "#000000" { String::new() } else { format!(", background {}", tl.background) },
        part.map_or(String::new(), |(a, b)| format!(", only from {} to {} s", secs(a), secs(b.min(tl.duration()))))
    );
    for (i, t) in tl.tracks.iter().enumerate() {
        let flags: Vec<&str> =
            [(t.muted, "muted"), (t.hidden, "hidden"), (t.solo, "solo"), (t.locked, "locked")].iter().filter(|f| f.0).map(|f| f.1).collect();
        let vol = if t.volume != 1.0 { format!(", volume {}", t.volume) } else { String::new() };
        let kind = if t.kind == TrackKind::Video { "video" } else { "audio" };
        let sep = if flags.is_empty() { "" } else { ", " };
        s += &format!("- {} {} ({kind}{vol}{sep}{}), place {i}", t.id, t.name, flags.join(", "));
        let all: Vec<&ClipView> = clips.iter().filter(|c| c.track == t.id).collect();
        s += &format!(": {}\n", if all.is_empty() { "empty".to_string() } else { track_part(tl, &all, part.unwrap_or((0.0, f64::MAX))) });
    }
    s
}

/// Gaps are said whole, though only a bit of one may be between `a` and `b`.
fn track_part(tl: &Timeline, all: &[&ClipView], (a, b): (f64, f64)) -> String {
    let (from, to) = (all.partition_point(|c| c.end <= a), all.partition_point(|c| c.start < b));
    let (before, next) = (from.checked_sub(1).map_or(0.0, |n| all[n].end), all.get(to));
    let on = &all[from..to.max(from)];
    let Some(first) = on.first() else {
        let gap = next.map_or(format!("nothing after {} s", secs(before)), |n| format!("gap {}–{} s", secs(before), secs(n.start)));
        return format!("{gap} ({} clips in all)", all.len());
    };
    let mut line = track_line(tl, on, if first.start > a { before } else { first.start });
    if let Some(n) = next.filter(|n| n.start > on[on.len() - 1].end + 0.5 / tl.fps as f64) {
        line.push(format!("gap {}–{} s", secs(on[on.len() - 1].end), secs(n.start)));
    }
    line.join("; ")
}

fn track_line(tl: &Timeline, on: &[&ClipView], from: f64) -> Vec<String> {
    let half = 0.5 / tl.fps as f64;
    let mut parts = vec![];
    let mut at = from;
    for (k, c) in on.iter().enumerate() {
        let gap = c.start - at;
        at = c.end;
        if on.len() > CLIPS_SAID && k >= CLIPS_SAID - 5 && k < on.len() - 5 {
            if k == CLIPS_SAID - 5 {
                let last = on[on.len() - 6];
                parts.push(format!("… {} more, {}#{}–{} ({}–{} s) …", on.len() - CLIPS_SAID, c.track_name, c.n, last.n, secs(c.start), secs(last.end)));
            }
            continue;
        }
        if gap > half {
            parts.push(format!("gap {}–{} s", secs(c.start - gap), secs(c.start)));
        }
        let kind = c.kind.map_or("missing".to_string(), |k| format!("{k:?}").to_lowercase());
        let mut from = if c.from > 0.0 { format!(" from {} s in", secs(c.from)) } else { String::new() };
        if c.volume != 1.0 { from += &format!(" volume {}", c.volume) }
        if c.fit != ClipFit::default() { from += &format!(" {:?}", c.fit).to_lowercase() }
        let item = c.item_n.map_or(String::new(), |n| format!(" #{n}"));
        parts.push(format!("{}#{} {} {kind}{item} \"{}\" {}–{} s{from}", c.track_name, c.n, c.id, c.name, secs(c.start), secs(c.end)));
    }
    parts
}

fn name_of(b: &Board, it: &Item) -> String {
    if it.kind == Kind::Text {
        let words: String = b.read_text(it).split_whitespace().collect::<Vec<_>>().join(" ");
        let cut: String = words.chars().take(50).collect();
        return if cut.len() < words.len() { cut + "…" } else { cut };
    }
    item_name(it)
}

pub fn clip_name(b: &Board, c: &Clip) -> String {
    match b.clip_item(&c.item, &c.file) {
        Some(it) => format!("{} \"{}\"", format!("{:?}", it.kind).to_lowercase(), name_of(b, it)),
        None => format!("missing item {}", c.item),
    }
}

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
