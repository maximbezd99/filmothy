//! Renders a timeline's `Plan` into pictures and sound. What's on top of what, which frame of a
//! clip is shown and how sounds mix is decided here; ffmpeg decodes, scales and encodes.
//! Frame `n` is the moment `n / fps`. A clip then shows the last of its source's frames that
//! started by that time, as a browser's video does.

mod audio;
mod color;
mod compose;
mod encode;
mod export;
mod job;
mod live;
mod lru;
mod pace;
mod pic;
mod reader;
mod sources;

pub use audio::{Levels, Limiter, RATE, levels};
pub use compose::{Drawing, frame_at, frame_jpeg};
pub use export::export;
pub use job::{Progress, RenderError};
pub use live::{AUDIO_LEAD, AUDIO_TYPE, LiveRequest, Quality, Take, live_audio, live_video, sound_start, video_type};
pub use pace::Pace;
pub use pic::Canvas;
pub use sources::Sources;

use std::path::PathBuf;

/// Times are in frames of the timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub background: [u8; 3],
    pub frames: u64,
    /// Lowest first.
    pub layers: Vec<Layer>,
    pub sounds: Vec<Sound>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub start: u64,
    pub frames: u64,
    pub visual: Visual,
    pub fit: Fit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Visual {
    /// `from`: seconds into the video.
    Video { file: PathBuf, from: f64 },
    Still { file: PathBuf },
    Text { text: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Contain,
    Cover,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub file: PathBuf,
    /// Seconds into the file.
    pub from: f64,
    pub start: u64,
    pub frames: u64,
    pub volume: f32,
}

impl Plan {
    pub fn at(&self, n: u64) -> impl Iterator<Item = &Layer> {
        self.layers.iter().filter(move |l| n >= l.start && n < l.start + l.frames)
    }

    pub fn time(&self, n: u64) -> f64 {
        n as f64 / self.fps as f64
    }

    pub fn frame_showing(&self, t: f64) -> u64 {
        (t * self.fps as f64 + 1e-6).floor().max(0.0) as u64
    }

    /// At most `max_w` wide, or its own size if that's 0. Even, as YUV 4:2:0 needs.
    pub fn size(&self, max_w: u32) -> (u32, u32) {
        let w = if max_w == 0 { self.width } else { max_w.clamp(16, self.width) };
        let h = (self.height as f64 * w as f64 / self.width as f64).round() as u32;
        (w & !1, h.max(2) & !1)
    }
}

impl Layer {
    pub fn source_time(&self, n: u64, fps: u32) -> f64 {
        let from = match &self.visual { Visual::Video { from, .. } => *from, _ => 0.0 };
        from + n.saturating_sub(self.start) as f64 / fps as f64
    }
}
