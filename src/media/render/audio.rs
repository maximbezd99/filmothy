//! Sound: each source decoded to samples (48 kHz, stereo, floats) and added
//! up at its volume; how loud the mix is, for whoever can't listen to it.

use super::{Plan, Sound};
use super::sources::Sources;
use crate::media::ffmpeg::Running;
use std::io::{Read, Write};

pub const RATE: u32 = 48_000;

/// Keeps a mix from going past full scale without cutting the tops off its waves: where it
/// would, it's turned down at once just enough, then back up gently (over about 150 ms). A
/// page mixing tracks itself does the same (web/timeline/limiter.js), so the preview sounds as
/// the export will. Below the ceiling it changes nothing.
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

    /// Stereo samples (interleaved), limited in place.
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

/// How far before where a sound's read from its decoding starts: compressed sound (AAC, MP3) is
/// decoded a piece at a time, each needing the one before, so the first after a jump comes out
/// silent or faint for its first several milliseconds.
const PREROLL: f64 = 0.1;

/// An ffmpeg reading `file`'s sound from `from` seconds in, exactly (decoded from a little before,
/// what's before `from` left out), as stereo samples at RATE.
pub(super) fn sound_from(sources: &Sources, file: &std::path::Path, from: f64) -> std::process::Command {
    let mut c = sources.ff.command();
    let before = from.clamp(0.0, PREROLL);
    if from - before > 0.0 {
        c.args(["-ss", &format!("{:.6}", from - before)]);
    }
    c.arg("-i").arg(file);
    if before > 0.0 {
        c.args(["-ss", &format!("{before:.6}")]);
    }
    c.args(["-vn", "-sn", "-ac", "2", "-ar", &RATE.to_string()]);
    c
}

/// A sound's samples, from `from` seconds in, for `seconds` (fewer if it ends sooner).
fn decode(sources: &Sources, s: &Sound, seconds: f64) -> Result<Vec<f32>, String> {
    let mut c = sound_from(sources, &s.file, s.from);
    c.args(["-t", &format!("{seconds:.6}"), "-f", "f32le", "pipe:1"]);
    let mut run = Running::start(c, true)?;
    let mut bytes = vec![];
    run.out.as_mut().unwrap().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    run.finish().map_err(|e| format!("{}: {e}", s.file.display()))?;
    Ok(bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect())
}

/// The mix of frames `from..to` (stereo, interleaved). Sounds without any
/// sound (a silent video) add nothing. -> the samples, and what couldn't be heard and why.
pub fn mix(sources: &Sources, plan: &Plan, from: u64, to: u64) -> (Vec<f32>, Vec<String>) {
    let fps = plan.fps as f64;
    let at = |frame: u64| (frame as f64 / fps * RATE as f64).round() as usize;
    let mut out = vec![0f32; (at(to) - at(from)) * 2];
    let mut missing = vec![];
    let heard: Vec<&Sound> = plan.sounds.iter()
        .filter(|s| s.start < to && s.start + s.frames > from && s.volume > 0.0)
        .filter(|s| sources.info(&s.file).map(|i| i.probe.has_audio).unwrap_or(false))
        .collect();
    let decoded: Vec<_> = std::thread::scope(|sc| {
        let made: Vec<_> = heard.iter().map(|s| {
            let skip = from.saturating_sub(s.start);
            let part = Sound { from: s.from + skip as f64 / fps, ..(*s).clone() };
            let seconds = (s.start + s.frames).min(to).saturating_sub(s.start.max(from)) as f64 / fps;
            sc.spawn(move || decode(sources, &part, seconds))
        }).collect();
        made.into_iter().map(|m| m.join().unwrap_or_else(|_| Err("decoding failed".into()))).collect()
    });
    for (s, samples) in heard.iter().zip(decoded) {
        let samples = match samples { Ok(v) => v, Err(e) => { missing.push(e); continue } };
        let first = (at(s.start.max(from)) - at(from)) * 2;
        let last = ((at((s.start + s.frames).min(to)) - at(from)) * 2).min(out.len());
        for (o, v) in out[first..last].iter_mut().zip(samples) {
            *o += v * s.volume;
        }
    }
    Limiter::new(RATE).run(&mut out);
    (out, missing)
}

/// Samples as a WAV file (32-bit float).
pub fn write_wav(w: &mut impl Write, samples: &[f32]) -> std::io::Result<()> {
    let data = (samples.len() * 4) as u32;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + data).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&3u16.to_le_bytes())?;                // IEEE float
    w.write_all(&2u16.to_le_bytes())?;                // channels
    w.write_all(&RATE.to_le_bytes())?;
    w.write_all(&(RATE * 8).to_le_bytes())?;          // bytes a second
    w.write_all(&8u16.to_le_bytes())?;                // bytes a frame
    w.write_all(&32u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&data.to_le_bytes())?;
    let bytes: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
    w.write_all(&bytes)
}

/// How loud a stretch of the mix is.
#[derive(Clone, Debug, serde::Serialize, PartialEq)]
pub struct Levels {
    /// Where it starts, in seconds.
    pub t: f64,
    /// Average loudness (RMS), in dB below full scale; -90 is silence.
    pub rms_db: f64,
    /// The loudest sample, in dB below full scale; 0 is clipping.
    pub peak_db: f64,
}

/// Loudness of each `step` seconds of a mix that starts at `t0`.
pub fn levels(samples: &[f32], t0: f64, step: f64) -> Vec<Levels> {
    let per = ((step * RATE as f64) as usize * 2).max(2);
    let db = |v: f64| if v <= 1e-9 { -90.0 } else { (20.0 * v.log10()).max(-90.0) };
    samples.chunks(per).enumerate().map(|(i, c)| {
        let rms = (c.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / c.len() as f64).sqrt();
        let peak = c.iter().fold(0f32, |m, v| m.max(v.abs())) as f64;
        Levels { t: t0 + i as f64 * step, rms_db: (db(rms) * 10.0).round() / 10.0, peak_db: (db(peak) * 10.0).round() / 10.0 }
    }).collect()
}
