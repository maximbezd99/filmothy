//! A timeline (or part of it) made into a video file: frames put together here,
//! one after another, piped into ffmpeg to be encoded, with the mixed sound.

use super::audio::{RATE, mix, write_wav};
use super::compose::draw_all;
use super::pace::{Pace, Paced};
use super::pic::{Frame, Pic};
use super::reader::VideoReader;
use super::sources::Sources;
use super::{Layer, Plan, Visual};
use crate::media::ffmpeg::Running;
use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    process::Stdio,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

/// How far a render is, and a way to stop it.
#[derive(Default, Debug)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}

/// What a layer shows while it's on: a video being read, or one picture.
enum Source {
    Video(Box<VideoReader>),
    Fixed(std::sync::Arc<Pic>),
    /// It can't be shown: why (until it's said).
    Failed(String),
    /// It can't be shown (said once).
    Gone,
}

/// Render frames `from..to` of `plan` to `out` (an MP4: H.264 and AAC), at most
/// `max_w` wide (0: full size). -> what couldn't be shown or heard, and why.
pub fn export(sources: &Sources, plan: &Plan, (from, to): (u64, u64), max_w: u32, out: &Path, scratch: &Path, progress: &Progress) -> Result<Vec<String>, String> {
    if to <= from {
        return Err("there's nothing to render there".into());
    }
    let size = plan.out_size(max_w);
    progress.total.store(to - from, Ordering::Relaxed);
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let (samples, mut missing) = mix(sources, plan, from, to);
    let wav = scratch.join(format!("{}.wav", out.file_stem().unwrap_or_default().to_string_lossy()));
    let part = out.with_extension("part.mp4");
    let written = (|| -> Result<(), String> {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&wav).map_err(|e| e.to_string())?);
        write_wav(&mut f, &samples).map_err(|e| e.to_string())?;
        f.flush().map_err(|e| e.to_string())?;
        drop(samples);
        let mut enc = encoder(sources, plan, size, &wav, &part)?;
        let mut pipe = enc.stdin().ok_or("ffmpeg took no frames")?;
        let fed = feed(sources, plan, (from, to), (size, Pace::FULL), scratch, progress, &mut pipe, &mut missing);
        drop(pipe);
        let done = enc.finish();
        fed?;
        done.map_err(|e| format!("encoding failed: {e}"))
    })();
    let _ = std::fs::remove_file(&wav);
    match written {
        Ok(()) => std::fs::rename(&part, out).map_err(|e| e.to_string())?,
        Err(e) => { let _ = std::fs::remove_file(&part); return Err(e) }
    }
    missing.sort();
    missing.dedup();
    Ok(missing)
}

/// ffmpeg, encoding raw frames from its input, with the sound from `wav`.
fn encoder(sources: &Sources, plan: &Plan, (w, h): (u32, u32), wav: &Path, out: &Path) -> Result<Running, String> {
    let mut c = sources.ff.command();
    // (frames come as YUV, BT.709: see pic.rs)
    c.args(["-y", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-s", &format!("{w}x{h}"), "-framerate", &plan.fps.to_string(), "-i", "pipe:0"]);
    c.arg("-i").arg(wav);
    c.args(["-map", "0:v:0", "-map", "1:a:0", "-c:v", "libx264", "-preset", "veryfast", "-crf", "18"]);
    c.args(["-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-c:a", "aac", "-b:a", "192k", "-ar", &RATE.to_string(), "-movflags", "+faststart", "-f", "mp4"]).arg(out);
    c.stdin(Stdio::piped());
    Running::start(c, false)
}

/// Put each frame together and hand it to the encoder (from a thread of its own,
/// so that the next frame is being made meanwhile), at `pace`.
#[allow(clippy::too_many_arguments)]
pub(super) fn feed(sources: &Sources, plan: &Plan, (from, to): (u64, u64), (size, pace): ((u32, u32), Pace), scratch: &Path, progress: &Progress, pipe: &mut (impl Write + Send), missing: &mut Vec<String>) -> Result<(), String> {
    use std::sync::mpsc::sync_channel;
    let (tx, made) = sync_channel::<Frame>(2);
    let (spare, back) = sync_channel::<Frame>(3);
    let mut paced = Paced::new(pace);
    std::thread::scope(|s| {
        let writer = s.spawn(move || -> Result<(), String> {
            for (k, f) in made.into_iter().enumerate() {
                pipe.write_all(&f.px).map_err(|e| format!("the encoder stopped taking frames: {e}"))?;
                progress.done.store(k as u64 + 1, Ordering::Relaxed);
                let _ = spare.try_send(f);
            }
            Ok(())
        });
        let mut on = open_all(sources, plan, from, size, scratch);
        let mut coming: HashMap<usize, std::thread::ScopedJoinHandle<'_, Source>> = HashMap::new();
        for n in from..to {
            // (what comes on within a second is made ready meanwhile)
            for (i, layer) in plan.layers.iter().enumerate() {
                if layer.start > n && layer.start <= n + plan.fps as u64 && layer.start < to && !coming.contains_key(&i) {
                    let t = layer.source_time(layer.start, plan.fps);
                    coming.insert(i, s.spawn(move || open(sources, layer, t, size, scratch)));
                }
            }
            for (i, layer) in plan.layers.iter().enumerate() {
                if layer.start == n && let Some(h) = coming.remove(&i) {
                    on.insert(i, h.join().unwrap_or_else(|_| Source::Failed("it couldn't be read".into())));
                }
            }
            if progress.cancel.load(Ordering::Relaxed) {
                drop(tx);
                let _ = writer.join();
                return Err("stopped".into());
            }
            paced.wait(1.0 / plan.fps as f64);
            let mut frame = back.try_recv().unwrap_or_else(|_| Frame::new(size));
            draw(sources, plan, n, (size, scratch), &mut on, &mut frame, missing);
            if tx.send(frame).is_err() {
                break;
            }
        }
        drop(tx);
        writer.join().unwrap_or_else(|_| Err("the encoder stopped".into()))
    })
}

/// The sources of the layers on at frame `n`, opened all at once (each takes a while, a video
/// above all: so the first frame is made sooner).
fn open_all(sources: &Sources, plan: &Plan, n: u64, size: (u32, u32), scratch: &Path) -> HashMap<usize, Source> {
    std::thread::scope(|s| {
        let opening: Vec<_> = plan.layers.iter().enumerate()
            .filter(|(_, l)| l.start <= n && n < l.start + l.frames)
            .map(|(i, l)| (i, s.spawn(move || open(sources, l, l.source_time(n, plan.fps), size, scratch))))
            .collect();
        opening.into_iter().map(|(i, h)| (i, h.join().unwrap_or_else(|_| Source::Failed("it couldn't be read".into())))).collect()
    })
}

/// A layer's source, opened `t` seconds in.
fn open(sources: &Sources, layer: &Layer, t: f64, size: (u32, u32), scratch: &Path) -> Source {
    let made = match &layer.visual {
        Visual::Video { file, .. } => VideoReader::open(sources, file, t, layer.fit, size, false).map(|r| Source::Video(Box::new(r))),
        Visual::Still { file } => sources.image(file, layer.fit, size).map(Source::Fixed),
        Visual::Text { text } => sources.card(text, scratch, size).map(Source::Fixed),
    };
    made.unwrap_or_else(Source::Failed)
}

/// Frame `n`, from the layers' sources (opened as they come on, let go as they end).
fn draw(sources: &Sources, plan: &Plan, n: u64, (size, scratch): ((u32, u32), &Path), on: &mut HashMap<usize, Source>, frame: &mut Frame, missing: &mut Vec<String>) {
    on.retain(|&i, _| { let l = &plan.layers[i]; n < l.start + l.frames });
    let showing: Vec<usize> = plan.layers.iter().enumerate().filter(|(_, l)| n >= l.start && n < l.start + l.frames).map(|(i, _)| i).collect();
    // (each video read on to the frame shown now, then all drawn)
    for &i in &showing {
        let layer = &plan.layers[i];
        let t = layer.source_time(n, plan.fps);
        let src = on.entry(i).or_insert_with(|| open(sources, layer, t, size, scratch));
        match src {
            Source::Video(r) => { r.at(t); }
            Source::Failed(e) => { missing.push(std::mem::take(e)); *src = Source::Gone }
            Source::Fixed(_) | Source::Gone => {}
        }
    }
    let pics: Vec<&Pic> = showing.iter().filter_map(|i| match &on[i] {
        Source::Video(r) => Some(r.pic()),
        Source::Fixed(p) => Some(&**p),
        Source::Gone | Source::Failed(_) => None,
    }).collect();
    draw_all(frame, &pics, plan.background);
}
