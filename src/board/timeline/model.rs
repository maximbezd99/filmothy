//! A timeline as it's kept in its file (`timelines/<name>.json`), and as it's
//! given to whoever reads it.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// A video edit: tracks of clips, each clip a stretch of something on the board.
///
/// Times are in seconds, on the timeline's frames (multiples of `1 / fps`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Timeline {
    /// Picture width in pixels (even).
    pub width: u32,
    /// Picture height in pixels (even).
    pub height: u32,
    /// Frames a second.
    pub fps: u32,
    /// Behind everything, as `#rrggbb`.
    #[serde(default = "black")]
    pub background: String,
    /// Goes up with every change. Give it with an edit (`rev`) to have the edit
    /// refused if someone else changed the timeline since you read it.
    #[serde(default)]
    pub rev: u64,
    /// Top first: a video track's pictures cover those of the tracks below it.
    /// Every track's sound is heard (unless muted).
    pub tracks: Vec<Track>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Track {
    /// Short and stable, e.g. `t2`.
    pub id: String,
    pub kind: TrackKind,
    /// e.g. `V1`, `Music`.
    pub name: String,
    /// Its sound isn't heard.
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// Its pictures aren't shown.
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// While any track is soloed, only soloed tracks are heard and seen.
    #[serde(default, skip_serializing_if = "is_false")]
    pub solo: bool,
    /// Its clips can't be changed (until it's unlocked).
    #[serde(default, skip_serializing_if = "is_false")]
    pub locked: bool,
    /// Loudness of everything on it: 1 is as it is, 0 silent, up to 4.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub volume: f64,
    /// In order of time; they never overlap.
    #[serde(default)]
    pub clips: Vec<Clip>,
}

/// What a track holds.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    /// Pictures: videos (with their sound), images and texts (as titles).
    Video,
    /// Sound: sounds, and the sound of videos.
    Audio,
}

/// A stretch of an item on the board, placed on a track.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Clip {
    /// Short and stable, e.g. `c7`.
    pub id: String,
    /// The board item it shows (any of its places).
    pub item: String,
    /// That item's file (kept so the clip still finds it if that place of it is deleted).
    #[serde(default)]
    pub file: String,
    /// Where it starts on the timeline, in seconds.
    pub start: f64,
    /// How long it's on, in seconds.
    pub duration: f64,
    /// For videos and sounds: where in them it starts, in seconds.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub from: f64,
    /// Its own loudness: 1 is as it is, 0 silent, up to 4.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub volume: f64,
    /// How its picture fills the frame.
    #[serde(default, skip_serializing_if = "ClipFit::is_default")]
    pub fit: ClipFit,
}

/// How a clip's picture fills the frame.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ClipFit {
    /// Whole, as large as fits; the tracks below show around it.
    #[default]
    Contain,
    /// Filling the frame, cut off where it sticks out.
    Cover,
}

impl ClipFit {
    fn is_default(&self) -> bool {
        *self == ClipFit::Contain
    }
}

impl Clip {
    pub fn end(&self) -> f64 {
        self.start + self.duration
    }
}

impl Timeline {
    /// A new, empty timeline: one video track and one audio track.
    pub fn new(width: u32, height: u32, fps: u32) -> Timeline {
        let track = |id: &str, kind, name: &str| Track { id: id.into(), kind, name: name.into(), muted: false, hidden: false, solo: false, locked: false, volume: 1.0, clips: vec![] };
        Timeline { width, height, fps, background: black(), rev: 0, tracks: vec![track("t1", TrackKind::Video, "V1"), track("t2", TrackKind::Audio, "A1")] }
    }

    /// How long it is: to the end of its last clip, in seconds.
    pub fn duration(&self) -> f64 {
        self.tracks.iter().flat_map(|t| &t.clips).map(Clip::end).fold(0.0, f64::max)
    }

    /// A time on the timeline's frames.
    pub fn snap(&self, t: f64) -> f64 {
        let f = self.fps as f64;
        ((t * f).round() / f * 1e6).round() / 1e6
    }

    /// The frame a time falls on.
    pub fn frame(&self, t: f64) -> u64 {
        (t * self.fps as f64).round().max(0.0) as u64
    }

    /// A track by its id, its name, or its place (0 is the top).
    pub fn track(&self, key: &str) -> Option<usize> {
        let key = key.trim();
        self.tracks.iter().position(|t| t.id == key)
            .or_else(|| self.tracks.iter().position(|t| t.name.eq_ignore_ascii_case(key)))
            .or_else(|| key.parse::<usize>().ok().filter(|&i| i < self.tracks.len()))
    }

    /// Where a clip is: (track, place on it).
    pub fn clip(&self, id: &str) -> Option<(usize, usize)> {
        self.tracks.iter().enumerate().find_map(|(t, tr)| tr.clips.iter().position(|c| c.id == id.trim()).map(|c| (t, c)))
    }

    /// A new id: `prefix` and a number not used yet.
    pub fn new_id(&self, prefix: char) -> String {
        self.new_id_besides(prefix, &[])
    }

    /// The same, none of `also` either (ids being placed, so not on a track now).
    pub fn new_id_besides(&self, prefix: char, also: &[&str]) -> String {
        let used = self.tracks.iter().map(|t| t.id.as_str()).chain(self.tracks.iter().flat_map(|t| t.clips.iter().map(|c| c.id.as_str()))).chain(also.iter().copied());
        let n = used.filter_map(|id| id.strip_prefix(prefix)?.parse::<u64>().ok()).max().unwrap_or(0);
        format!("{prefix}{}", n + 1)
    }

    /// Whether a track is seen and heard (hidden and muted aside): none is soloed, or it is.
    pub fn plays(&self, track: &Track) -> bool {
        track.solo || !self.tracks.iter().any(|t| t.solo)
    }
}

/// A timeline's picture size, from what its file says (16:9 if it can't be read).
pub fn shape_of(text: &str) -> (f64, f64) {
    #[derive(Deserialize)]
    struct Shape { width: f64, height: f64 }
    serde_json::from_str::<Shape>(text).ok().filter(|s| s.width >= 1.0 && s.height >= 1.0).map_or((16.0, 9.0), |s| (s.width, s.height))
}

fn black() -> String {
    "#000000".into()
}
fn one() -> f64 {
    1.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_false(v: &bool) -> bool {
    !*v
}
