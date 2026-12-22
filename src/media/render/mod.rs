//! Rendering a timeline: what's shown and heard at each moment (a `Plan`, made
//! by the board from a timeline), turned into pictures and sound.
//!
//! ffmpeg only decodes and encodes, through pipes; what's on top of what, where
//! each clip starts and which of its frames is shown is decided here. The page's
//! preview follows the same rules (web/timeline/), so both show the same frames:
//!
//! - Time is counted in frames of the timeline (`fps`); frame `n` is the moment `n / fps`.
//! - At that moment a clip shows its source at `from + (n - start) / fps` seconds:
//!   the source's frame that's on screen then (the last one that started by then),
//!   as a browser's video shows it.
//! - Layers are drawn lowest first, each fitted into the picture (`Fit`), over the
//!   background. What a layer doesn't cover (its letterbox) is see-through.
//! - Sounds are mixed by adding them, each at its volume, then held within full scale.

mod audio;
mod color;
mod compose;
mod export;
mod kept;
mod live;
mod pace;
mod pic;
mod reader;
mod sources;

pub use audio::{Levels, Limiter, RATE, levels, mix};
pub use compose::{Canvas, frame_at, frame_jpeg};
pub use export::{Progress, export};
pub use live::{AUDIO_LEAD, AUDIO_TYPE, Take, live_audio, live_audio_paced, live_video, live_video_paced, sound_start, video_type, Quality};
pub use pace::Pace;
pub use sources::{Info, Sources, still_of_image, text_card};

use std::path::PathBuf;

/// What a timeline shows and plays, in the order it's drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Behind everything (RGB).
    pub background: [u8; 3],
    /// How long it is, in frames.
    pub frames: u64,
    /// Lowest first.
    pub layers: Vec<Layer>,
    pub sounds: Vec<Sound>,
}

/// Something shown for a while.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// Its first frame on the timeline.
    pub start: u64,
    /// For how many frames.
    pub frames: u64,
    pub visual: Visual,
    pub fit: Fit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Visual {
    /// A video, from `from` seconds into it.
    Video { file: PathBuf, from: f64 },
    /// A picture.
    Still { file: PathBuf },
    /// Words on a see-through card.
    Text { text: String },
}

/// How a picture is fitted into the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fit {
    /// Whole, as large as fits; the rest is see-through.
    #[default]
    Contain,
    /// Filling the frame; what sticks out is cut off.
    Cover,
}

/// Something heard for a while.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub file: PathBuf,
    /// From this many seconds into the file.
    pub from: f64,
    /// Its first frame on the timeline.
    pub start: u64,
    pub frames: u64,
    /// 1 is as it is.
    pub volume: f32,
}

impl Plan {
    /// The layers shown at frame `n`, lowest first.
    pub fn at(&self, n: u64) -> impl Iterator<Item = &Layer> {
        self.layers.iter().filter(move |l| n >= l.start && n < l.start + l.frames)
    }

    /// Seconds of frame `n`.
    pub fn time(&self, n: u64) -> f64 {
        n as f64 / self.fps as f64
    }

    /// The frame at `t` seconds (the one showing then).
    pub fn frame(&self, t: f64) -> u64 {
        (t * self.fps as f64 + 1e-6).floor().max(0.0) as u64
    }

    /// A smaller picture of the same shape, at most `max_w` wide (even sizes, as video needs).
    pub fn size_within(&self, max_w: u32) -> (u32, u32) {
        let w = max_w.clamp(16, self.width);
        let h = (self.height as f64 * w as f64 / self.width as f64).round() as u32;
        (w & !1, (h.max(2)) & !1)
    }
}

impl Layer {
    /// Seconds into its source at frame `n` of the timeline.
    pub fn source_time(&self, n: u64, fps: u32) -> f64 {
        let from = match &self.visual { Visual::Video { from, .. } => *from, _ => 0.0 };
        from + n.saturating_sub(self.start) as f64 / fps as f64
    }
}
