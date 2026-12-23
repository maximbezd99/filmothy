use super::audio::{mix, sample_at, wav_header};
use super::compose::{Drawing, draw_all};
use super::encode::{Encoding, frames_in};
use super::job::{Progress, RenderError};
use super::pace::{Pace, Paced};
use super::pic::{Frame, Pic};
use super::reader::{Key, VideoReader};
use super::{Layer, Visual};
use crate::media::ffmpeg::Running;
use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    process::Stdio,
    sync::{Arc, atomic::Ordering},
};

enum LayerInput {
    Video(Box<VideoReader>),
    Fixed(Arc<Pic>),
    /// Why, until that's said; then it's `Gone`.
    Failed(String),
    Gone,
}

/// -> what couldn't be shown or heard, and why.
pub fn export(d: Drawing, (from, to): (u64, u64), out: &Path, progress: &Progress) -> Result<Vec<String>, RenderError> {
    if to <= from {
        return Err(RenderError::Failed("there's nothing to render there".into()));
    }
    progress.total.store(to - from, Ordering::Relaxed);
    std::fs::create_dir_all(d.scratch).map_err(|e| e.to_string())?;
    let wav = d.scratch.join(format!("{}.wav", out.file_stem().unwrap_or_default().to_string_lossy()));
    let part = out.with_extension("part.mp4");
    let made = mix_to_wav(d, (from, to), &wav, progress).and_then(|mut missing| {
        missing.extend(encode(d, (from, to), &wav, &part, progress)?);
        Ok(missing)
    });
    let _ = std::fs::remove_file(&wav);
    let mut missing = match made {
        Ok(m) => m,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    std::fs::rename(&part, out).map_err(|e| e.to_string())?;
    missing.sort();
    missing.dedup();
    Ok(missing)
}

fn mix_to_wav(d: Drawing, (from, to): (u64, u64), wav: &Path, progress: &Progress) -> Result<Vec<String>, RenderError> {
    let span = sample_at(d.plan, from)..sample_at(d.plan, to);
    let mut f = std::io::BufWriter::new(std::fs::File::create(wav).map_err(|e| e.to_string())?);
    wav_header(&mut f, span.len()).map_err(|e| e.to_string())?;
    let missing = mix(d.sources, d.plan, span, Pace::FULL, progress, &mut f)?;
    f.flush().map_err(|e| e.to_string())?;
    Ok(missing)
}

fn encode(d: Drawing, frames: (u64, u64), wav: &Path, out: &Path, progress: &Progress) -> Result<Vec<String>, RenderError> {
    let mut c = d.sources.ff.command();
    c.arg("-y");
    frames_in(&mut c, d.size, d.plan.fps);
    c.arg("-i").arg(wav).args(["-map", "0:v:0", "-map", "1:a:0"]);
    Encoding::SHARP.video(&mut c);
    Encoding::SHARP.audio(&mut c);
    c.args(["-movflags", "+faststart", "-f", "mp4"]).arg(out);
    c.stdin(Stdio::piped());
    let mut enc = Running::without_output(c)?;
    let mut pipe = enc.stdin().ok_or("ffmpeg took no frames")?;
    let missing = feed(d, frames, Pace::FULL, progress, &mut pipe)?;
    drop(pipe);
    enc.finish().map_err(|e| format!("encoding failed: {e}"))?;
    Ok(missing)
}

pub(super) fn feed(d: Drawing, (from, to): (u64, u64), pace: Pace, progress: &Progress, pipe: &mut (impl Write + Send)) -> Result<Vec<String>, RenderError> {
    use std::sync::mpsc::sync_channel;
    let (tx, made) = sync_channel::<Frame>(2);
    let (spare, back) = sync_channel::<Frame>(3);
    let (plan, mut paced, mut missing) = (d.plan, Paced::new(pace), vec![]);
    std::thread::scope(|s| {
        let writer = s.spawn(move || -> Result<(), String> {
            for (k, f) in made.into_iter().enumerate() {
                pipe.write_all(&f.px).map_err(|e| format!("the encoder stopped taking frames: {e}"))?;
                progress.done.store(k as u64 + 1, Ordering::Relaxed);
                let _ = spare.try_send(f);
            }
            Ok(())
        });
        let mut on = open_all(d, from);
        let mut coming: HashMap<usize, std::thread::ScopedJoinHandle<'_, LayerInput>> = HashMap::new();
        for n in from..to {
            // What comes on within a second is opened meanwhile, as it takes a while.
            for (i, layer) in plan.layers.iter().enumerate() {
                if layer.start > n && layer.start <= n + plan.fps as u64 && layer.start < to && !coming.contains_key(&i) {
                    let t = layer.source_time(layer.start, plan.fps);
                    coming.insert(i, s.spawn(move || open(d, layer, t)));
                }
            }
            for (i, layer) in plan.layers.iter().enumerate() {
                if layer.start == n && let Some(h) = coming.remove(&i) {
                    on.insert(i, h.join().unwrap_or_else(|_| LayerInput::Failed("it couldn't be read".into())));
                }
            }
            if progress.cancelled() {
                drop(tx);
                let _ = writer.join();
                return Err(RenderError::Stopped);
            }
            paced.wait(1.0 / plan.fps as f64);
            let mut frame = back.try_recv().unwrap_or_else(|_| Frame::new(d.size));
            draw(d, n, &mut on, &mut frame, &mut missing);
            if tx.send(frame).is_err() {
                break;
            }
        }
        drop(tx);
        writer.join().unwrap_or_else(|_| Err("the encoder stopped".into()))?;
        Ok(missing)
    })
}

fn open_all(d: Drawing, n: u64) -> HashMap<usize, LayerInput> {
    std::thread::scope(|s| {
        let opening: Vec<_> = d.plan.layers.iter().enumerate()
            .filter(|(_, l)| l.start <= n && n < l.start + l.frames)
            .map(|(i, l)| (i, s.spawn(move || open(d, l, l.source_time(n, d.plan.fps)))))
            .collect();
        opening.into_iter().map(|(i, h)| (i, h.join().unwrap_or_else(|_| LayerInput::Failed("it couldn't be read".into())))).collect()
    })
}

fn open(d: Drawing, layer: &Layer, t: f64) -> LayerInput {
    let made = match &layer.visual {
        Visual::Video { file, .. } => d.sources.info(file).and_then(|info| {
            let key = Key { file: file.clone(), fit: layer.fit, size: d.size };
            VideoReader::open(&d.sources.ff, info, key, t, false)
        }).map(|r| LayerInput::Video(Box::new(r))),
        _ => d.picture(layer, t).map(LayerInput::Fixed),
    };
    made.unwrap_or_else(LayerInput::Failed)
}

fn draw(d: Drawing, n: u64, on: &mut HashMap<usize, LayerInput>, frame: &mut Frame, missing: &mut Vec<String>) {
    let plan = d.plan;
    on.retain(|&i, _| { let l = &plan.layers[i]; n < l.start + l.frames });
    let showing: Vec<usize> = plan.layers.iter().enumerate().filter(|(_, l)| n >= l.start && n < l.start + l.frames).map(|(i, _)| i).collect();
    for &i in &showing {
        let layer = &plan.layers[i];
        let t = layer.source_time(n, plan.fps);
        let input = on.entry(i).or_insert_with(|| open(d, layer, t));
        match input {
            LayerInput::Video(r) => {
                r.at(t);
                missing.extend(r.failure());
            }
            LayerInput::Failed(e) => { missing.push(std::mem::take(e)); *input = LayerInput::Gone }
            LayerInput::Fixed(_) | LayerInput::Gone => {}
        }
    }
    let pics: Vec<&Pic> = showing.iter().filter_map(|i| match &on[i] {
        LayerInput::Video(r) => Some(r.pic()),
        LayerInput::Fixed(p) => Some(&**p),
        LayerInput::Gone | LayerInput::Failed(_) => None,
    }).collect();
    draw_all(frame, &pics, plan.background);
}
