//! A timeline's pictures and sound streamed as fragmented MP4, which is what a Media Source takes.
//! Never made far ahead: paced (`Pace`), and no faster than the pieces are taken. While they
//! aren't, the pipes fill up and everything waits; once nobody takes them, everything stops.

use super::audio::{mix, sample_at};
use super::compose::Drawing;
use super::encode::{Encoding, frames_in, sound_in};
use super::export::feed;
use super::job::{Progress, RenderError};
use super::pace::Pace;
use super::sources::Sources;
use super::Plan;
use crate::media::ffmpeg::Running;
use std::{
    io::Read,
    path::Path,
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::Ordering,
};

/// Takes each piece; false: nobody takes them any more.
pub type Take<'a> = &'a mut (dyn FnMut(Vec<u8>) -> bool + Send);

pub const AUDIO_TYPE: &str = "audio/mp4; codecs=\"mp4a.40.2\"";

/// The AAC encoder's priming, in samples (as many as each of its frames holds): the sound's pieces
/// start this much before the moment asked for, and nothing in them says so.
pub const AUDIO_LEAD: u32 = 1024;

/// On a grid of whole AAC frames, so that the frames of any two streams fall in the same places: a player
/// going from one to the other would else cover part of a frame, and put the rest out by that much.
pub fn sound_start(plan: &Plan, from: u64) -> usize {
    sample_at(plan, from) / AUDIO_LEAD as usize * AUDIO_LEAD as usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// At most this wide, up to `PREVIEW_MAX`.
    Preview(u32),
    Full,
}

impl Quality {
    pub const PREVIEW_MAX: u32 = 1920;

    pub fn max_width(self) -> u32 {
        match self {
            Quality::Preview(w) => w.clamp(16, Self::PREVIEW_MAX),
            Quality::Full => 0,
        }
    }

    fn encoding(self) -> Encoding {
        if self == Quality::Full { Encoding::SHARP } else { Encoding::QUICK }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveRequest {
    pub from: u64,
    pub quality: Quality,
    pub pace: Pace,
}

impl LiveRequest {
    pub fn new(from: u64, quality: Quality) -> LiveRequest {
        LiveRequest { from, quality, pace: Pace::PLAY }
    }

    pub fn size(&self, plan: &Plan) -> (u32, u32) {
        plan.size(self.quality.max_width())
    }
}

/// -> what couldn't be shown, and why.
pub fn live_video(sources: &Sources, plan: &Plan, req: LiveRequest, scratch: &Path, take: Take) -> Result<Vec<String>, String> {
    let size = req.size(plan);
    let mut c = sources.ff.command();
    frames_in(&mut c, size, plan.fps);
    req.quality.encoding().video(&mut c);
    c.args(live_h264(size));
    c.args(["-g", &(plan.fps / 2).max(1).to_string(), "-bf", "0"]);
    c.args(["-an", "-f", "mp4", "-movflags", "empty_moov+default_base_moof+frag_every_frame", "-flush_packets", "1", "pipe:1"]);
    let d = Drawing { sources, plan, size, scratch };
    stream(c, take, |progress, pipe| feed(d, (req.from, plan.frames), req.pace, progress, pipe))
}

fn live_h264((w, h): (u32, u32)) -> [&'static str; 8] {
    // One thread up to 720p is several times real time; more cut the frame in slices, which costs
    // more for each frame, and at full speed they'd fight over the cores.
    let threads = match w * h { n if n <= 1280 * 720 => "1", n if n <= 1920 * 1088 => "2", _ => "4" };
    ["-tune", "zerolatency", "-profile:v", "high", "-level", level((w, h)).0, "-threads", threads]
}

/// As ffmpeg's -level, and as a codec string has it.
fn level((w, h): (u32, u32)) -> (&'static str, &'static str) {
    if w * h <= 1920 * 1088 { ("4.0", "28") } else { ("5.1", "33") }
}

pub fn video_type(size: (u32, u32)) -> String {
    format!("video/mp4; codecs=\"avc1.6400{}\"", level(size).1)
}

/// -> what couldn't be heard, and why.
pub fn live_audio(sources: &Sources, plan: &Plan, req: LiveRequest, take: Take) -> Result<Vec<String>, String> {
    let mut c = sources.ff.command();
    sound_in(&mut c);
    req.quality.encoding().audio(&mut c);
    c.args(["-f", "mp4", "-movflags", "empty_moov+default_base_moof", "-frag_duration", "100000", "-flush_packets", "1", "pipe:1"]);
    // Its head start isn't slowed: sound is little work, and a stream made again begins sooner.
    let pace = Pace { rush: f64::INFINITY, ..req.pace };
    let span = sound_start(plan, req.from)..sample_at(plan, plan.frames);
    stream(c, take, |progress, pipe| mix(sources, plan, span, pace, progress, pipe))
}

#[derive(PartialEq)]
enum Handed {
    Ended,
    NotTaken,
    Failed(String),
}

fn stream(mut c: Command, take: Take, make: impl FnOnce(&Progress, &mut ChildStdin) -> Result<Vec<String>, RenderError>) -> Result<Vec<String>, String> {
    c.stdin(Stdio::piped());
    let mut enc = Running::with_output(c)?;
    let mut pipe = enc.stdin().ok_or("ffmpeg took nothing in")?;
    let out = enc.out.take().ok_or("ffmpeg gave nothing")?;
    let progress = Progress::default();
    let (made, handed) = std::thread::scope(|s| {
        let handing = s.spawn(|| {
            let handed = hand_on(out, take);
            if handed != Handed::Ended {
                progress.cancel.store(true, Ordering::Relaxed);
            }
            handed
        });
        let made = make(&progress, &mut pipe);
        drop(pipe);
        (made, handing.join().unwrap_or_else(|_| Handed::Failed("handing on failed".into())))
    });
    let done = enc.finish();
    match handed {
        Handed::NotTaken => Ok(vec![]),
        Handed::Failed(why) => Err(why),
        Handed::Ended => {
            done.map_err(|e| format!("encoding failed: {e}"))?;
            made.map_err(|e| e.to_string())
        }
    }
}

/// Owns `out`, as dropping it is what stops ffmpeg.
fn hand_on(mut out: ChildStdout, take: Take) -> Handed {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match out.read(&mut buf) {
            Ok(0) => return Handed::Ended,
            Ok(n) => if !take(buf[..n].to_vec()) { return Handed::NotTaken },
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Handed::Failed(format!("ffmpeg's output couldn't be read: {e}")),
        }
    }
}
