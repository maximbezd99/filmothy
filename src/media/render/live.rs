//! A timeline played as it's made, for a page to show while the rest is still being made: its
//! pictures and its sound, each encoded as they come and handed on in pieces (fragmented MP4,
//! what a browser's Media Source takes). Frames are put together as for an export (export.rs);
//! sounds are read as they're reached and mixed a tenth of a second at a time.
//!
//! Nothing is made far ahead: whoever takes the pieces sets the pace. While they don't take
//! them, everything waits (the pipes fill up); once they're gone, everything stops.

use super::audio::RATE;
use super::export::{Progress, feed};
use super::sources::Sources;
use super::{Plan, Sound};
use crate::media::ffmpeg::{Running, read_full};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::Path,
    process::{ChildStdout, Stdio},
    sync::atomic::Ordering,
};

/// Takes each piece made; false: nobody's taking them any more (so stop).
pub type Take<'a> = &'a mut (dyn FnMut(Vec<u8>) -> bool + Send);

/// What a browser needs to be told the pieces are (a Media Source's type).
pub const AUDIO_TYPE: &str = "audio/mp4; codecs=\"mp4a.40.2\"";

/// Samples the AAC encoder puts before the sound (its priming): the sound's pieces start this much
/// before the moment they were asked from. (Nothing says so in them, so a player can't know.)
pub const AUDIO_LEAD: u32 = 1024;

/// The pictures from frame `from` to the end, at most `max_w` wide, as fragmented MP4 (H.264).
pub fn live_video(sources: &Sources, plan: &Plan, from: u64, max_w: u32, scratch: &Path, take: Take) -> Result<(), String> {
    let (w, h) = plan.out_size(max_w);
    let mut c = sources.ff.command();
    // (frames come as YUV, BT.709: made here, see Canvas::yuv420)
    c.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-s", &format!("{w}x{h}"), "-framerate", &plan.fps.to_string(), "-i", "pipe:0"]);
    c.args(live_h264(&sources.ff.h264));
    // (each frame sent as it's made, a key frame each half second)
    c.args(["-g", &(plan.fps / 2).max(1).to_string(), "-bf", "0", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-an", "-f", "mp4", "-movflags", "empty_moov+default_base_moof+frag_every_frame", "-flush_packets", "1", "pipe:1"]);
    c.stdin(Stdio::piped());
    let mut enc = Running::start(c, true)?;
    let mut pipe = enc.stdin().ok_or("ffmpeg took no frames")?;
    let out = enc.out.take().ok_or("ffmpeg gave nothing")?;
    let progress = Progress::default();
    let fed = std::thread::scope(|s| {
        s.spawn(|| { hand_on(out, take); progress.cancel.store(true, Ordering::Relaxed) });
        let mut missing = vec![];
        let fed = feed(sources, plan, (from, plan.frames), (w, h), scratch, &progress, &mut pipe, &mut missing);
        drop(pipe);
        fed
    });
    let done = enc.finish();
    if progress.cancel.load(Ordering::Relaxed) { Ok(()) } else { fed.and(done) }
}

/// The H.264 encoder, set for going as fast as frames come (not for the smallest file).
fn live_h264(h264: &[String]) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    match h264.get(1).map(String::as_str) {
        Some("libx264") => s(&["-c:v", "libx264", "-preset", "superfast", "-tune", "zerolatency", "-crf", "21", "-profile:v", "high", "-level", "4.0"]),
        Some("h264_videotoolbox") => s(&["-c:v", "h264_videotoolbox", "-realtime", "1", "-q:v", "65", "-allow_sw", "1", "-profile:v", "high", "-level", "4.0"]),
        _ => h264.to_vec(),
    }
}

/// What a browser needs to be told the pictures are.
pub fn video_type(h264: &[String]) -> &'static str {
    match h264.get(1).map(String::as_str) {
        Some("libx264" | "h264_videotoolbox") => "video/mp4; codecs=\"avc1.640028\"",
        _ => "video/mp4; codecs=\"avc1.42E028\"",
    }
}

/// The sound from frame `from` to the end, as fragmented MP4 (AAC).
pub fn live_audio(sources: &Sources, plan: &Plan, from: u64, take: Take) -> Result<(), String> {
    let mut c = sources.ff.command();
    c.args(["-f", "f32le", "-ar", &RATE.to_string(), "-ac", "2", "-i", "pipe:0", "-c:a", "aac", "-b:a", "160k"]);
    c.args(["-f", "mp4", "-movflags", "empty_moov+default_base_moof", "-frag_duration", "250000", "-flush_packets", "1", "pipe:1"]);
    c.stdin(Stdio::piped());
    let mut enc = Running::start(c, true)?;
    let mut pipe = enc.stdin().ok_or("ffmpeg took no sound")?;
    let out = enc.out.take().ok_or("ffmpeg gave nothing")?;
    let progress = Progress::default();
    let mixed = std::thread::scope(|s| {
        s.spawn(|| { hand_on(out, take); progress.cancel.store(true, Ordering::Relaxed) });
        let mixed = mix_on(sources, plan, from, &progress, &mut pipe);
        drop(pipe);
        mixed
    });
    let done = enc.finish();
    if progress.cancel.load(Ordering::Relaxed) { Ok(()) } else { mixed.and(done) }
}

/// What ffmpeg makes, handed on as it comes, till it ends or isn't taken.
/// (Letting go of its output then stops it.)
fn hand_on(mut out: ChildStdout, take: Take) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match out.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => if !take(buf[..n].to_vec()) { return },
        }
    }
}

/// A tenth of a second, in sample frames.
const STEP: usize = RATE as usize / 10;

/// The mix from frame `from` on, written to `pipe` a tenth of a second at a time (stereo f32le).
fn mix_on(sources: &Sources, plan: &Plan, from: u64, progress: &Progress, pipe: &mut impl Write) -> Result<(), String> {
    let fps = plan.fps as f64;
    let at = |frame: u64| (frame as f64 / fps * RATE as f64).round() as usize;
    let heard: Vec<&Sound> = plan.sounds.iter()
        .filter(|s| s.start + s.frames > from && s.volume > 0.0)
        .filter(|s| sources.info(&s.file).map(|i| i.probe.has_audio).unwrap_or(false))
        .collect();
    let (first, last) = (at(from), at(plan.frames));
    let mut reading: HashMap<usize, Reader> = HashMap::new();
    let mut buf = vec![0f32; STEP * 2];
    let mut a = first;
    while a < last {
        if progress.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let b = (a + STEP).min(last);
        buf.iter_mut().for_each(|v| *v = 0.0);
        for (i, s) in heard.iter().enumerate() {
            let (sa, sb) = (at(s.start), at(s.start + s.frames));
            let (lo, hi) = (a.max(sa), b.min(sb));
            if lo >= hi {
                if b >= sb { reading.remove(&i); }
                continue;
            }
            // (opened where it's first heard: at its start, or part way in)
            let r = reading.entry(i).or_insert_with(|| Reader::open(sources, s, (lo - sa) as f64 / RATE as f64));
            r.add(&mut buf[(lo - a) * 2..(hi - a) * 2], s.volume);
        }
        let bytes: Vec<u8> = buf[..(b - a) * 2].iter().flat_map(|v| v.clamp(-1.0, 1.0).to_le_bytes()).collect();
        pipe.write_all(&bytes).map_err(|e| format!("the encoder stopped taking sound: {e}"))?;
        a = b;
    }
    Ok(())
}

/// A sound being read, as it's heard: its samples, stereo, at RATE.
struct Reader {
    run: Option<Running>,
    bytes: Vec<u8>,
}

impl Reader {
    /// Sound `s`, `into` seconds in. (One that can't be read is silent.)
    fn open(sources: &Sources, s: &Sound, into: f64) -> Reader {
        let mut c = sources.ff.command();
        let from = s.from + into;
        if from > 0.0 {
            c.args(["-ss", &format!("{from:.6}")]);
        }
        c.arg("-i").arg(&s.file).args(["-vn", "-sn", "-ac", "2", "-ar", &RATE.to_string(), "-f", "f32le", "pipe:1"]);
        Reader { run: Running::start(c, true).ok(), bytes: vec![] }
    }

    /// Its next samples, at `volume`, added to `into` (silence once it's ended).
    fn add(&mut self, into: &mut [f32], volume: f32) {
        self.bytes.resize(into.len() * 4, 0);
        let got = self.run.as_mut().and_then(|r| r.out.as_mut()).is_some_and(|o| read_full(o, &mut self.bytes));
        if !got {
            self.run = None;
            return;
        }
        for (o, b) in into.iter_mut().zip(self.bytes.as_chunks::<4>().0) {
            *o += f32::from_le_bytes(*b) * volume;
        }
    }
}
