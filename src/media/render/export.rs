//! A timeline (or part of it) made into a video file: frames put together here,
//! one after another, piped into ffmpeg to be encoded, with the mixed sound.

use super::audio::{RATE, mix, write_wav};
use super::compose::Canvas;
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
    Fixed(std::sync::Arc<Vec<u8>>),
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
        let fed = feed(sources, plan, (from, to), size, scratch, progress, &mut pipe, &mut missing);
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
    // (frames come as YUV, BT.709: made here, see Canvas::yuv420)
    c.args(["-y", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-s", &format!("{w}x{h}"), "-framerate", &plan.fps.to_string(), "-i", "pipe:0"]);
    c.arg("-i").arg(wav);
    c.args(["-map", "0:v:0", "-map", "1:a:0"]).args(&sources.ff.h264);
    c.args(["-pix_fmt", "yuv420p", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    c.args(["-c:a", "aac", "-b:a", "192k", "-ar", &RATE.to_string(), "-movflags", "+faststart", "-f", "mp4"]).arg(out);
    c.stdin(Stdio::piped());
    Running::start(c, false)
}

/// Put each frame together and hand it to the encoder (from a thread of its own,
/// so that the next frame is being made meanwhile).
#[allow(clippy::too_many_arguments)]
pub(super) fn feed(sources: &Sources, plan: &Plan, (from, to): (u64, u64), size: (u32, u32), scratch: &Path, progress: &Progress, pipe: &mut (impl Write + Send), missing: &mut Vec<String>) -> Result<(), String> {
    use std::sync::mpsc::sync_channel;
    let (tx, made) = sync_channel::<Canvas>(2);
    let (spare, back) = sync_channel::<Canvas>(3);
    let (to_write, converted) = sync_channel::<Vec<u8>>(2);
    let (spare_yuv, back_yuv) = sync_channel::<Vec<u8>>(3);
    std::thread::scope(|s| {
        // (three at once: frames are put together, turned into YUV, and written)
        s.spawn(move || {
            for c in made {
                let mut yuv = back_yuv.try_recv().unwrap_or_default();
                c.yuv420(&mut yuv);
                let _ = spare.try_send(c);
                if to_write.send(yuv).is_err() {
                    break;
                }
            }
        });
        let writer = s.spawn(move || -> Result<(), String> {
            for (k, yuv) in converted.into_iter().enumerate() {
                pipe.write_all(&yuv).map_err(|e| format!("the encoder stopped taking frames: {e}"))?;
                progress.done.store(k as u64 + 1, Ordering::Relaxed);
                let _ = spare_yuv.try_send(yuv);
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
            let mut canvas = back.try_recv().unwrap_or_else(|_| Canvas::new(size, plan.background));
            draw(sources, plan, n, size, scratch, &mut on, &mut canvas, missing);
            if tx.send(canvas).is_err() {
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
#[allow(clippy::too_many_arguments)]
fn draw(sources: &Sources, plan: &Plan, n: u64, size: (u32, u32), scratch: &Path, on: &mut HashMap<usize, Source>, canvas: &mut Canvas, missing: &mut Vec<String>) {
    on.retain(|&i, _| { let l = &plan.layers[i]; n < l.start + l.frames });
    let mut first = true;
    for (i, layer) in plan.layers.iter().enumerate() {
        if n < layer.start || n >= layer.start + layer.frames {
            continue;
        }
        let t = layer.source_time(n, plan.fps);
        let src = on.entry(i).or_insert_with(|| open(sources, layer, t, size, scratch));
        if let Source::Failed(e) = src {
            missing.push(std::mem::take(e));
            *src = Source::Gone;
        }
        let p: &[u8] = match src {
            Source::Video(r) => r.at(t),
            Source::Fixed(p) => p,
            Source::Gone | Source::Failed(_) => continue,
        };
        if first { canvas.base(p, plan.background) } else { canvas.over(p) }
        first = false;
    }
    if first {
        canvas.clear(plan.background);
    }
}
