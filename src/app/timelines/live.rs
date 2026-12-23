//! A timeline's pictures or sound, sent to a page's preview as they're made.
//! Only so many are made at once: a page asking again for the same part replaces what it asked
//! for before, and past the limits the oldest stops.

use super::AppState;
use crate::error::{Error, Result};
use crate::media::render::{AUDIO_LEAD, AUDIO_TYPE, LiveRequest, Quality, RATE, live_audio, live_video, sound_start, video_type};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::{Receiver, channel};
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LivePart {
    Video,
    Audio,
}

impl LivePart {
    fn name(self) -> &'static str {
        match self {
            LivePart::Video => "pictures",
            LivePart::Audio => "sound",
        }
    }
}

/// Two pages', with pictures and sound each.
const PER_TIMELINE: usize = 4;
const IN_ALL: usize = 8;
/// Not taken from for this long, its page is gone: one lets go after 30 s paused.
const UNTAKEN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Lives(Arc<Mutex<Made>>);

#[derive(Default)]
struct Made {
    next: u64,
    /// Oldest first.
    on: Vec<Live>,
}

struct Live {
    n: u64,
    timeline: String,
    /// A page's own id and what it asked for: asked again, this one stops.
    who: Option<(String, LivePart)>,
    stop: watch::Sender<bool>,
}

impl Lives {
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

struct Ends(Arc<Mutex<Made>>, u64);

impl Drop for Ends {
    fn drop(&mut self) {
        let n = self.1;
        if let Ok(mut m) = self.0.lock() { m.on.retain(|l| l.n != n) }
    }
}

impl AppState {
    pub async fn timeline_live(&self, id: &str, part: LivePart, t: f64, quality: Quality, who: Option<String>) -> Result<LiveOut> {
        let media = self.media()?.clone();
        let (plan, _, scratch) = self.plan_for(id).await?;
        if !t.is_finite() || t < 0.0 {
            return Err(Error::invalid("t is a time in seconds, 0 or more"));
        }
        let from = plan.frame_showing(t);
        if from >= plan.frames {
            return Err(Error::invalid(format!("{t} s is at or past the end ({:.3} s)", plan.time(plan.frames))));
        }
        let req = LiveRequest::new(from, quality);
        let size = req.size(&plan);
        let kind = match part { LivePart::Video => video_type(size), LivePart::Audio => AUDIO_TYPE.to_string() };
        let starts = match part {
            LivePart::Video => plan.time(from),
            LivePart::Audio => (sound_start(&plan, from) as f64 - AUDIO_LEAD as f64) / RATE as f64,
        };
        let (tx, rx) = channel::<Vec<u8>>(4);
        let (n, mut stop) = self.lives.open(id, who, part);
        let ends = Ends(self.lives.0.clone(), n);
        let rt = tokio::runtime::Handle::current();
        let id = id.to_string();
        tokio::task::spawn_blocking(move || {
            let _ends = ends;
            let mut take = |piece: Vec<u8>| rt.block_on(async {
                tokio::select! {
                    sent = tx.send(piece) => sent.is_ok(),
                    _ = stop.wait_for(|s| *s) => false,
                    _ = tokio::time::sleep(UNTAKEN) => false,
                }
            });
            let made = match part {
                LivePart::Video => std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())
                    .and_then(|_| live_video(&media, &plan, req, &scratch, &mut take)),
                LivePart::Audio => live_audio(&media, &plan, req, &mut take),
            };
            let said = match made {
                Ok(missing) => missing,
                Err(e) => vec![e],
            };
            for why in said {
                eprintln!("Timeline {id}, its {} from {t} s: {why}", part.name());
            }
        });
        Ok(LiveOut { kind, starts, size: (part == LivePart::Video).then_some(size), pieces: rx })
    }
}

pub struct LiveOut {
    /// A Media Source type.
    pub kind: String,
    /// Seconds into the timeline.
    pub starts: f64,
    pub size: Option<(u32, u32)>,
    pub pieces: Receiver<Vec<u8>>,
}
