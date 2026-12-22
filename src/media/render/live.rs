//! A timeline played as it's made, for a page to show while the rest is still being made: its
//! pictures and its sound, each encoded as they come and handed on in pieces (fragmented MP4,
//! what a browser's Media Source takes). Frames are put together as for an export (export.rs);
//! sounds are read as they're reached and mixed a tenth of a second at a time.
//!
//! Nothing is made far ahead: after a head start, a little faster than it plays (see pace.rs),
//! and never faster than whoever takes the pieces. While they don't take them, everything
//! waits (the pipes fill up); once they're gone, everything stops.

use super::audio::{Limiter, RATE, sound_from};
use super::export::{Progress, feed};
use super::pace::{Pace, Paced};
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
/// It's also how many samples each of its frames holds.
pub const AUDIO_LEAD: u32 = 1024;

/// The sample the sound from frame `from` begins at: on the timeline's grid of whole AAC frames
/// (from 0), at or before the frame's time. So the frames of any two of its streams fall in the
/// same places, and a player going from one to the other part way never puts a part of one frame
/// over another (which would put the rest of the sound out by that much).
pub fn sound_start(plan: &Plan, from: u64) -> usize {
    let at = (from as f64 / plan.fps as f64 * RATE as f64).round() as usize;
    at / AUDIO_LEAD as usize * AUDIO_LEAD as usize
}

/// How a timeline played as it's made looks and sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// At most so wide (as a page shows it), made quickly: a little softer than the export.
    Preview(u32),
    /// As the export is: the timeline's own size, as sharp, its sound as clear.
    Full,
}

impl Quality {
    /// The size its pictures are made at, for `plan`.
    pub fn size(self, plan: &Plan) -> (u32, u32) {
        match self {
            Quality::Preview(max_w) => plan.out_size(max_w.max(16)),
            Quality::Full => plan.out_size(0),
        }
    }
}

/// The pictures from frame `from` to the end, as fragmented MP4 (H.264), made at the pace a
/// page playing them needs (`Pace::PLAY`).
pub fn live_video(sources: &Sources, plan: &Plan, (from, quality): (u64, Quality), scratch: &Path, take: Take) -> Result<(), String> {
    live_video_paced(sources, plan, (from, quality), Pace::PLAY, scratch, take)
}

/// `live_video`, at `pace`.
pub fn live_video_paced(sources: &Sources, plan: &Plan, (from, quality): (u64, Quality), pace: Pace, scratch: &Path, take: Take) -> Result<(), String> {
    let (w, h) = quality.size(plan);
    let mut c = sources.ff.command();
    // (frames come as YUV, BT.709: see pic.rs)
    c.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-s", &format!("{w}x{h}"), "-framerate", &plan.fps.to_string(), "-i", "pipe:0"]);
    c.args(live_h264((w, h), quality));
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
        let fed = feed(sources, plan, (from, plan.frames), ((w, h), pace), scratch, &progress, &mut pipe, &mut missing);
        drop(pipe);
        fed
    });
    let done = enc.finish();
    if progress.cancel.load(Ordering::Relaxed) { Ok(()) } else { fed.and(done) }
}

/// The H.264 encoder, set for going as fast as frames come (not for the smallest file),
/// for frames `w`×`h`.
fn live_h264((w, h): (u32, u32), quality: Quality) -> [&'static str; 14] {
    // (one thread up to 720p does several times real time; more cut the frame in slices,
    // which costs more for each frame, and at full speed they'd only fight over the cores)
    let threads = match w * h { n if n <= 1280 * 720 => "1", n if n <= 1920 * 1088 => "2", _ => "4" };
    // (as sharp as the export: its settings, export.rs)
    let (preset, crf) = if quality == Quality::Full { ("veryfast", "18") } else { ("superfast", "21") };
    ["-c:v", "libx264", "-preset", preset, "-tune", "zerolatency", "-crf", crf, "-profile:v", "high", "-level", level((w, h)).0, "-threads", threads]
}

/// The H.264 level pictures `w`×`h` need (as ffmpeg's -level, and as a codec string has it).
fn level((w, h): (u32, u32)) -> (&'static str, &'static str) {
    if w * h <= 1920 * 1088 { ("4.0", "28") } else { ("5.1", "33") }
}

/// What a browser needs to be told pictures `w`×`h` are (H.264, High profile).
pub fn video_type(size: (u32, u32)) -> String {
    format!("video/mp4; codecs=\"avc1.6400{}\"", level(size).1)
}

/// The sound from frame `from` to the end, as fragmented MP4 (AAC), made at the pace a
/// page playing it needs (`Pace::PLAY`, but its head start at once: it's little work).
pub fn live_audio(sources: &Sources, plan: &Plan, (from, quality): (u64, Quality), take: Take) -> Result<(), String> {
    live_audio_paced(sources, plan, (from, quality), Pace { rush: f64::INFINITY, ..Pace::PLAY }, take)
}

/// `live_audio`, at `pace`. (In pieces of a tenth of a second: a stream made again, after a
/// change, begins as soon as can be.)
pub fn live_audio_paced(sources: &Sources, plan: &Plan, (from, quality): (u64, Quality), pace: Pace, take: Take) -> Result<(), String> {
    let mut c = sources.ff.command();
    c.args(["-f", "f32le", "-ar", &RATE.to_string(), "-ac", "2", "-i", "pipe:0", "-c:a", "aac"]);
    // (as clear as the export's, export.rs)
    c.args(["-b:a", if quality == Quality::Full { "192k" } else { "160k" }, "-f", "mp4", "-movflags", "empty_moov+default_base_moof", "-frag_duration", "100000", "-flush_packets", "1", "pipe:1"]);
    c.stdin(Stdio::piped());
    let mut enc = Running::start(c, true)?;
    let mut pipe = enc.stdin().ok_or("ffmpeg took no sound")?;
    let out = enc.out.take().ok_or("ffmpeg gave nothing")?;
    let progress = Progress::default();
    let mixed = std::thread::scope(|s| {
        s.spawn(|| { hand_on(out, take); progress.cancel.store(true, Ordering::Relaxed) });
        let mixed = mix_on(sources, plan, (from, pace), &progress, &mut pipe);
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

/// The mix from frame `from` on, written to `pipe` a tenth of a second at a time (stereo f32le), at `pace`.
fn mix_on(sources: &Sources, plan: &Plan, (from, pace): (u64, Pace), progress: &Progress, pipe: &mut impl Write) -> Result<(), String> {
    let fps = plan.fps as f64;
    let at = |frame: u64| (frame as f64 / fps * RATE as f64).round() as usize;
    let heard: Vec<&Sound> = plan.sounds.iter()
        .filter(|s| s.start + s.frames > from && s.volume > 0.0)
        .filter(|s| sources.info(&s.file).map(|i| i.probe.has_audio).unwrap_or(false))
        .collect();
    let (first, last) = (sound_start(plan, from), at(plan.frames));
    let mut reading: HashMap<usize, Reader> = HashMap::new();
    let mut buf = vec![0f32; STEP * 2];
    let mut bytes = Vec::with_capacity(STEP * 8);
    let mut paced = Paced::new(pace);
    let mut limiter = Limiter::new(RATE);
    let mut a = first;
    while a < last {
        if progress.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let b = (a + STEP).min(last);
        paced.wait((b - a) as f64 / RATE as f64);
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
        limiter.run(&mut buf[..(b - a) * 2]);
        bytes.clear();
        bytes.extend(buf[..(b - a) * 2].iter().flat_map(|v| v.to_le_bytes()));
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
        let mut c = sound_from(sources, &s.file, s.from + into);
        c.args(["-f", "f32le", "pipe:1"]);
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
