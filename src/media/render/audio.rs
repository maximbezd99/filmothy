use super::job::{Progress, RenderError};
use super::pace::{Pace, Paced};
use super::sources::Sources;
use super::{Plan, Sound};
use crate::media::ffmpeg::{Running, read_most};
use std::{collections::HashMap, io::Write, ops::Range, path::{Path, PathBuf}, process::Command};

pub const RATE: u32 = 48_000;

const STEP: usize = RATE as usize / 10;

/// How long before it's heard a sound's ffmpeg is started, in samples: it takes a moment.
const OPEN_AHEAD: usize = RATE as usize;

/// Keeps a mix within full scale without clipping: turned down at once just enough, then back up gently.
pub struct Limiter {
    gain: f32,
    back: f32,
}

impl Limiter {
    pub const CEILING: f32 = 0.98;
    pub const RELEASE: f32 = 0.15;

    pub fn new(rate: u32) -> Limiter {
        Limiter { gain: 1.0, back: 1.0 - (-1.0 / (Self::RELEASE * rate as f32)).exp() }
    }

    pub fn run(&mut self, samples: &mut [f32]) {
        for f in samples.as_chunks_mut::<2>().0 {
            self.gain += (1.0 - self.gain) * self.back;
            let peak = f[0].abs().max(f[1].abs()) * self.gain;
            if peak > Self::CEILING {
                self.gain *= Self::CEILING / peak;
            }
            f[0] *= self.gain;
            f[1] *= self.gain;
        }
    }
}

pub fn sample_at(plan: &Plan, n: u64) -> usize {
    (n as f64 / plan.fps as f64 * RATE as f64).round() as usize
}

/// `span`: samples from the timeline's start. `out` gets stereo f32le. -> what couldn't be heard, and why.
pub fn mix(sources: &Sources, plan: &Plan, span: Range<usize>, pace: Pace, progress: &Progress, out: &mut impl Write) -> Result<Vec<String>, RenderError> {
    let mut missing = vec![];
    let heard = heard(sources, plan, &span, &mut missing);
    let mut reading: HashMap<usize, SoundReader> = HashMap::new();
    let (mut buf, mut bytes) = (vec![0f32; STEP * 2], Vec::with_capacity(STEP * 8));
    let (mut paced, mut limiter) = (Paced::new(pace), Limiter::new(RATE));
    let mut a = span.start;
    while a < span.end {
        if progress.cancelled() {
            return Err(RenderError::Stopped);
        }
        let b = (a + STEP).min(span.end);
        paced.wait((b - a) as f64 / RATE as f64);
        let part = &mut buf[..(b - a) * 2];
        part.fill(0.0);
        for (i, &(s, first, last)) in heard.iter().enumerate() {
            if last <= a {
                reading.remove(&i);
                continue;
            }
            if first >= b + OPEN_AHEAD {
                continue;
            }
            let reader = reading.entry(i).or_insert_with(|| SoundReader::open(sources, s, (a.max(first) - first) as f64 / RATE as f64));
            let (lo, hi) = (a.max(first), b.min(last));
            if lo < hi {
                reader.add(&mut part[(lo - a) * 2..(hi - a) * 2], s.volume, &mut missing);
            }
        }
        limiter.run(part);
        bytes.clear();
        bytes.extend(part.iter().flat_map(|v| v.to_le_bytes()));
        out.write_all(&bytes).map_err(|e| RenderError::Failed(format!("the mixed sound couldn't be handed on: {e}")))?;
        a = b;
    }
    Ok(missing)
}

/// Each with the samples it starts and ends at.
fn heard<'a>(sources: &Sources, plan: &'a Plan, span: &Range<usize>, missing: &mut Vec<String>) -> Vec<(&'a Sound, usize, usize)> {
    let mut out = vec![];
    for s in plan.sounds.iter().filter(|s| s.volume > 0.0) {
        let (first, last) = (sample_at(plan, s.start), sample_at(plan, s.start + s.frames));
        if first >= span.end || last <= span.start {
            continue;
        }
        match sources.info(&s.file) {
            Ok(info) if info.probe.has_audio => out.push((s, first, last)),
            Ok(_) => {}
            Err(e) => missing.push(e),
        }
    }
    out
}

/// Decoding starts this many seconds early: AAC and MP3 need the piece before, so the first one after
/// a jump comes out silent or faint.
const PREROLL: f64 = 0.1;

fn sound_from(sources: &Sources, file: &Path, from: f64) -> Command {
    let mut c = sources.ff.command();
    let before = from.clamp(0.0, PREROLL);
    if from - before > 0.0 {
        c.args(["-ss", &format!("{:.6}", from - before)]);
    }
    c.arg("-i").arg(file);
    if before > 0.0 {
        c.args(["-ss", &format!("{before:.6}")]);
    }
    c.args(["-vn", "-sn", "-ac", "2", "-ar", &RATE.to_string(), "-f", "f32le", "pipe:1"]);
    c
}

struct SoundReader {
    file: PathBuf,
    failed: Option<String>,
    run: Option<Running>,
    bytes: Vec<u8>,
}

impl SoundReader {
    fn open(sources: &Sources, s: &Sound, into: f64) -> SoundReader {
        let (run, failed) = match Running::with_output(sound_from(sources, &s.file, s.from + into)) {
            Ok(r) => (Some(r), None),
            Err(e) => (None, Some(e)),
        };
        SoundReader { file: s.file.clone(), failed, run, bytes: vec![] }
    }

    fn add(&mut self, into: &mut [f32], volume: f32, missing: &mut Vec<String>) {
        if let Some(run) = &mut self.run {
            self.bytes.resize(into.len() * 4, 0);
            let got = run.out.as_mut().map_or(0, |o| read_most(o, &mut self.bytes));
            for (o, v) in into.iter_mut().zip(samples(&self.bytes[..got])) {
                *o += v * volume;
            }
            if got < self.bytes.len() {
                self.failed = self.run.take().and_then(|r| r.finish().err());
            }
        }
        if let Some(why) = self.failed.take() {
            missing.push(format!("{}: {why}", self.file.display()));
        }
    }
}

pub fn samples(bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b))
}

/// `frames`: samples of each channel; they're 32-bit float stereo at `RATE`.
pub fn wav_header(w: &mut impl Write, frames: usize) -> std::io::Result<()> {
    let data = (frames * 8) as u32;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&3u16.to_le_bytes())?; // IEEE float
    w.write_all(&2u16.to_le_bytes())?;
    w.write_all(&RATE.to_le_bytes())?;
    w.write_all(&(RATE * 8).to_le_bytes())?;
    w.write_all(&8u16.to_le_bytes())?;
    w.write_all(&32u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data.to_le_bytes())
}

#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct Levels {
    pub t: f64,
    /// RMS, in dB from full scale; -90 is silence.
    pub rms_db: f64,
    pub peak_db: f64,
}

/// One for each `step` seconds of frames `from..to`. -> also what couldn't be heard, and why.
pub fn levels(sources: &Sources, plan: &Plan, (from, to): (u64, u64), step: f64) -> Result<(Vec<Levels>, Vec<String>), String> {
    let mut bytes = vec![];
    let span = sample_at(plan, from)..sample_at(plan, to);
    let missing = mix(sources, plan, span, Pace::FULL, &Progress::default(), &mut bytes).map_err(|e| e.to_string())?;
    let per = ((step * RATE as f64) as usize * 2).max(2);
    let db = |v: f64| if v <= 1e-9 { -90.0 } else { (20.0 * v.log10()).max(-90.0) };
    let all: Vec<f32> = samples(&bytes).collect();
    let t0 = plan.time(from);
    let levels = all.chunks(per).enumerate().map(|(i, c)| {
        let rms = (c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / c.len() as f64).sqrt();
        let peak = c.iter().fold(0f32, |m, v| m.max(v.abs())) as f64;
        Levels { t: t0 + i as f64 * step, rms_db: (db(rms) * 10.0).round() / 10.0, peak_db: (db(peak) * 10.0).round() / 10.0 }
    }).collect();
    Ok((levels, missing))
}
