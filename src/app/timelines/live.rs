//! A timeline played as it's made (media::render::live): its pictures or its sound from a
//! time on, handed on in pieces as they're made, for the page's preview to play.
//!
//! Only so many are made at once (Lives): a page asking again for the same part of the same
//! timeline replaces what it asked for before, and past the limits the oldest stops. One that
//! isn't taken from for a long while (its page gone without a word) stops too.

use super::AppState;
use crate::error::{Error, Result};
use crate::media::render::{AUDIO_LEAD, AUDIO_TYPE, RATE, live_audio, live_video, sound_start, video_type, Quality};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{Receiver, channel};
use tokio::sync::watch;

/// Which part: the pictures, or the sound (mixed).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LivePart {
    Video,
    Audio,
}

/// Streams made at once, of one timeline (two pages' pictures and sound) and in all.
const PER_TIMELINE: usize = 4;
const IN_ALL: usize = 8;
/// A piece not taken for this long: whoever asked is gone (a page lets go after 30 s paused).
const UNTAKEN: Duration = Duration::from_secs(60);

/// The streams being made, oldest first.
#[derive(Default)]
pub struct Lives(Arc<Mutex<Made>>);

#[derive(Default)]
struct Made {
    next: u64,
    on: Vec<Live>,
}

struct Live {
    n: u64,
    timeline: String,
    /// Who asked (a page's own id) and for what: asked again, this one stops.
    who: Option<(String, LivePart)>,
    stop: watch::Sender<bool>,
}

impl Lives {
    /// A new stream of `timeline`'s `part`, for `who`: the one it replaces, and the oldest past
    /// the limits, told to stop. -> its number, and the word to stop.
    fn open(&self, timeline: &str, who: Option<String>, part: LivePart) -> (u64, watch::Receiver<bool>) {
        let mut m = self.0.lock().unwrap();
        let who = who.map(|w| (w, part));
        let stop = |l: &Live| { let _ = l.stop.send(true); };
        m.on.retain(|l| {
            let same = who.is_some() && l.who == who && l.timeline == timeline;
            if same { stop(l) }
            !same
        });
        while m.on.iter().filter(|l| l.timeline == timeline).count() >= PER_TIMELINE {
            let i = m.on.iter().position(|l| l.timeline == timeline).unwrap_or(0);
            stop(&m.on.remove(i));
        }
        while m.on.len() >= IN_ALL {
            stop(&m.on.remove(0));
        }
        let (tx, rx) = watch::channel(false);
        m.next += 1;
        let n = m.next;
        m.on.push(Live { n, timeline: timeline.to_string(), who, stop: tx });
        (n, rx)
    }
}

/// Takes stream `n` off the list when it ends, however it ends.
struct Ends(Arc<Mutex<Made>>, u64);

impl Drop for Ends {
    fn drop(&mut self) {
        let n = self.1;
        if let Ok(mut m) = self.0.lock() { m.on.retain(|l| l.n != n) }
    }
}

impl AppState {
    /// Timeline `id`'s pictures or sound, from `t` seconds on, at `quality` (as a preview, at most
    /// 1920 wide, or as the export), for `who` (a page's own id, if it gave one). -> what they are,
    /// where they start and the pieces as they're made (LiveOut). They're made only as fast as
    /// they're taken; when the receiver is let go of, or this is replaced, making them stops.
    pub async fn timeline_live(&self, id: &str, part: LivePart, t: f64, quality: Quality, who: Option<String>) -> Result<LiveOut> {
        let media = self.media()?.clone();
        let (plan, _, scratch) = self.plan_for(id).await?;
        if !t.is_finite() || t < 0.0 {
            return Err(Error::invalid("t is a time in seconds, 0 or more"));
        }
        let from = plan.frame(t);
        if from >= plan.frames {
            return Err(Error::invalid(format!("{t} s is at or past the end ({:.3} s)", plan.time(plan.frames))));
        }
        let quality = match quality { Quality::Preview(w) => Quality::Preview(w.clamp(16, 1920)), q => q };
        let size = quality.size(&plan);
        let kind = match part { LivePart::Video => video_type(size), LivePart::Audio => AUDIO_TYPE.to_string() };
        let starts = match part {
            LivePart::Video => plan.time(from),
            LivePart::Audio => (sound_start(&plan, from) as f64 - AUDIO_LEAD as f64) / RATE as f64,
        };
        let (tx, rx) = channel::<Vec<u8>>(4);
        let (n, mut stop) = self.lives.open(id, who, part);
        let ends = Ends(self.lives.0.clone(), n);
        let rt = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _ends = ends;
            // (handed on as it's taken; not once it's to stop, or when nobody's taken any for long)
            let mut take = |piece: Vec<u8>| rt.block_on(async {
                tokio::select! {
                    sent = tx.send(piece) => sent.is_ok(),
                    _ = stop.wait_for(|s| *s) => false,
                    _ = tokio::time::sleep(UNTAKEN) => false,
                }
            });
            let _ = std::fs::create_dir_all(&scratch);
            let _ = match part {
                LivePart::Video => live_video(&media, &plan, (from, quality), &scratch, &mut take),
                LivePart::Audio => live_audio(&media, &plan, (from, quality), &mut take),
            };
        });
        Ok(LiveOut { kind, starts, size: (part == LivePart::Video).then_some(size), pieces: rx })
    }
}

/// A timeline's pictures or sound as they're made (`timeline_live`).
pub struct LiveOut {
    /// What they are (a Media Source type).
    pub kind: String,
    /// The moment on the timeline they start at (s).
    pub starts: f64,
    /// The pictures' size.
    pub size: Option<(u32, u32)>,
    pub pieces: Receiver<Vec<u8>>,
}
