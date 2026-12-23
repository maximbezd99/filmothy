use serde::Deserialize;
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct CreateTimeline {
    /// What it's called (shown on the board).
    pub name: Option<String>,
    /// `16:9` (1920x1080, the default), `9:16` (1080x1920, for phones), `1:1`, `4:5`, `4:3`, `3:4` or `21:9`.
    pub aspect: Option<String>,
    /// Or an exact picture size, e.g. `1280x720`.
    pub size: Option<String>,
    /// Frames a second (default 30).
    pub fps: Option<u32>,
    /// Background colour `#rrggbb` (default black).
    pub background: Option<String>,
    /// Edits to make at once (as in edit_timeline), e.g. the clips to put on it.
    #[schema(value_type = Option<Vec<Object>>)]
    pub ops: Option<Vec<Value>>,
    /// Page name (or id) to put it on (default: the first page).
    pub page: Option<String>,
    /// Left edge on the board, in canvas px. Omit (with y) to auto-place.
    pub x: Option<f64>,
    /// Top edge on the board.
    pub y: Option<f64>,
    /// Put it in a free spot in this zone (its tag, or its id).
    pub zone: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct TimelineId {
    /// The timeline's item id. Leave it out to list the board's timelines.
    pub id: Option<String>,
    /// Also say what changed since this revision (yours, or the user's edits in the page): each
    /// clip moved, trimmed, added or removed, and what each edit since did.
    pub since: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct EditTimeline {
    /// The timeline's item id.
    pub id: String,
    /// The edits, made in order, all or none. Each is an object with `op`.
    /// Say a track by its name (`V1`), id (`t1`) or place (`0` is the top); a clip by its id (`c3`),
    /// its place on its track (`V1#2` the second, `V1#-1` the last) or a moment (`V1@12.5`, the
    /// clip on V1 at 12.5 s; good for a part made by split_clip earlier in the same list).
    /// Times are seconds. `?`: may be left out.
    /// - `add_clip` {item, track?, start?, duration?, from?, volume?, fit?, mode?}: put a board item on a track.
    ///   track: a track, or `new` (a track of its own); left out, the first that fits. start: after the
    ///   track's last clip. duration: the rest of a video or sound, 3 s for an image or text. from: where
    ///   in the video or sound to start. volume 0–4 (1 as it is). fit: `contain` (whole) or `cover` (fill).
    ///   e.g. {"op":"add_clip","item":"<id>","track":"V1","start":4,"duration":2.5}
    /// - `update_clip` {clip, track?, start?, duration?, from?, volume?, fit?, mode?, item?, ripple?}: move,
    ///   trim or change a clip; give only what changes. item: show another board item in the same place
    ///   for as long. ripple: what follows on its track moves by as much as its end did.
    ///   e.g. {"op":"update_clip","clip":"V1#2","duration":3,"ripple":true}
    /// - `remove_clip` {clip, ripple?}: ripple closes the gap. e.g. {"op":"remove_clip","clip":"c4","ripple":true}
    /// - `split_clip` {clip, at}: cut in two at time at; the second part is a new clip (say it as V1@<at>).
    /// - `move_clips` {clips: [...], by? | to?, tracks?, mode?}: move clips together, `by` seconds (positive:
    ///   later, negative: earlier) or so the first starts at `to`; tracks: also that many tracks down (+) or up (-).
    ///   e.g. {"op":"move_clips","clips":["c4","c5"],"by":-1.5}
    /// - `swap_clips` {a, b}: two clips trade places (what's between moves by the difference in their
    ///   lengths). e.g. {"op":"swap_clips","a":"V1#2","b":"V1#3"}
    /// - `shift` {at, by, tracks?}: everything starting at or after `at` moves by `by` (positive makes room,
    ///   negative closes it). e.g. {"op":"shift","at":12,"by":2}
    /// - `remove_clips` {clips: [...], ripple?}
    /// - `close_gap` {track, at, all_tracks?}: what follows the gap at `at` moves back to meet what's
    ///   before it (all_tracks: on every track). e.g. {"op":"close_gap","track":"V1","at":7.5}
    /// - `add_track` {kind: video|audio, name?, at?}: a video track goes on top, an audio one at the bottom.
    ///   e.g. {"op":"add_track","kind":"audio","name":"Music"}
    /// - `update_track` {track, name?, muted?, hidden?, solo?, locked?, volume?}
    ///   e.g. {"op":"update_track","track":"Music","volume":0.3}
    /// - `move_track` {track, to}, `remove_track` {track}
    /// - `set` {aspect? | width? height?, fps?, background?}: aspect 16:9, 9:16, 1:1, 4:5, 4:3, 3:4 or 21:9.
    ///   e.g. {"op":"set","aspect":"9:16"}
    ///
    /// `mode` (when a clip would overlap others on its track): `fail` (default: refused, saying what's in
    /// the way), `overwrite` (cut away what it covers) or `insert` (move what follows later).
    #[serde(default)]
    #[schema(value_type = Vec<Object>)]
    pub ops: Vec<Value>,
    /// Make the edits only if the timeline is still at this revision (`rev`), so as not to undo someone
    /// else's changes (if it moved on, the error says what changed).
    pub rev: Option<u64>,
    /// Only see what the edits would make (what each would do, what would change, and the timeline
    /// after): nothing is kept.
    #[serde(default)]
    pub dry_run: bool,
    /// Undo: put the timeline back as it was at this revision first (as a new revision), then make
    /// `ops` (if any). The revision before your last edit is its `rev` - 1. The app keeps each
    /// timeline's last 50 or so revisions, made since it started.
    pub revert_to: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct ViewTimeline {
    /// The timeline's item id.
    pub id: String,
    /// One frame at this time (seconds).
    pub t: Option<f64>,
    /// Or frames at exactly these times (at most 48).
    pub times: Option<Vec<f64>>,
    /// Or `count` frames evenly spread from `from` to `to` (default: 8 over all of it).
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub count: Option<u32>,
    /// Width of each frame in pixels (default: 960 for one frame, 320 for several).
    pub width: Option<u32>,
}

#[derive(Deserialize, ToSchema)]
pub struct TimelineLevels {
    /// The timeline's item id.
    pub id: String,
    /// From/to seconds (default: all of it).
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// Seconds in each stretch (default 0.5).
    pub step: Option<f64>,
}

#[derive(Deserialize, ToSchema)]
pub struct RenderTimeline {
    /// The timeline's item id.
    pub id: String,
    /// From/to seconds (default: all of it).
    pub from: Option<f64>,
    pub to: Option<f64>,
    /// At most this wide, in pixels (default: full size). Smaller renders quicker.
    pub width: Option<u32>,
    /// Put the video on the board beside the timeline (default: yes for all of it, no for a part).
    pub add_to_board: Option<bool>,
    /// Wait up to this many seconds for it to finish (default 60, at most 300). 0: don't wait.
    pub wait: Option<u64>,
}

#[derive(Deserialize, ToSchema)]
pub struct CheckRender {
    /// The render's id.
    pub id: String,
    /// Wait up to this many seconds for it to finish (default 0, at most 300).
    pub wait: Option<u64>,
    /// Stop it.
    #[serde(default)]
    pub stop: bool,
}
