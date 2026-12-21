//! A timeline played as it's made (media::render::live): its pictures or its sound from a
//! time on, handed on in pieces as they're made, for the page's preview to play.

use super::AppState;
use crate::error::{Error, Result};
use crate::media::render::{AUDIO_LEAD, AUDIO_TYPE, RATE, live_audio, live_video, video_type};
use tokio::sync::mpsc::{Receiver, channel};

/// Which of the two.
#[derive(Clone, Copy)]
pub enum LivePart {
    Video,
    Audio,
}

impl AppState {
    /// Timeline `id`'s pictures (at most `width` wide) or sound, from `t` seconds on.
    /// -> what they are (a Media Source type), the moment on the timeline they start at (s),
    /// and the pieces as they're made. They're made only as fast as they're taken; when the
    /// receiver is let go of, making them stops.
    pub async fn timeline_live(&self, id: &str, part: LivePart, t: f64, width: u32) -> Result<(String, f64, Receiver<Vec<u8>>)> {
        let media = self.media()?.clone();
        let (plan, _, scratch) = self.plan_for(id).await?;
        if !t.is_finite() || t < 0.0 {
            return Err(Error::invalid("t is a time in seconds, 0 or more"));
        }
        let from = plan.frame(t);
        if from >= plan.frames {
            return Err(Error::invalid(format!("{t} s is at or past the end ({:.3} s)", plan.time(plan.frames))));
        }
        let kind = match part { LivePart::Video => video_type(&media.ff.h264), LivePart::Audio => AUDIO_TYPE }.to_string();
        let starts = plan.time(from) - match part { LivePart::Video => 0.0, LivePart::Audio => AUDIO_LEAD as f64 / RATE as f64 };
        let (tx, rx) = channel::<Vec<u8>>(4);
        tokio::task::spawn_blocking(move || {
            let mut take = |piece: Vec<u8>| tx.blocking_send(piece).is_ok();
            let _ = std::fs::create_dir_all(&scratch);
            let _ = match part {
                LivePart::Video => live_video(&media, &plan, from, width.clamp(16, 1920), &scratch, &mut take),
                LivePart::Audio => live_audio(&media, &plan, from, &mut take),
            };
        });
        Ok((kind, starts, rx))
    }
}
