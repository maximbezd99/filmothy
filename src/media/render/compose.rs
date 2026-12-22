//! Putting a frame together: each layer's picture over the ones below it (in YUV:
//! see pic.rs); and frames to look at, as RGBA or JPEG.

use super::pic::{Frame, Pic};
use super::sources::Sources;
use super::{Layer, Plan, Visual};
use std::{path::Path, sync::Arc, time::SystemTime};

/// A frame to look at: RGBA, opaque.
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Canvas {
    /// Just the background.
    pub fn new((w, h): (u32, u32), bg: [u8; 3]) -> Canvas {
        let px = [bg[0], bg[1], bg[2], 255].repeat(w as usize * h as usize);
        Canvas { w, h, px }
    }

    /// As a JPEG.
    pub fn jpeg(&self, quality: u8) -> Result<Vec<u8>, String> {
        let rgb: Vec<u8> = self.px.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
            .encode(&rgb, self.w, self.h, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
}

/// A layer's picture at frame `n`, fitted to `size`.
pub fn picture(sources: &Sources, plan: &Plan, layer: &Layer, n: u64, size: (u32, u32), scratch: &Path) -> Result<Arc<Pic>, String> {
    match &layer.visual {
        Visual::Video { file, .. } => sources.video_frame(file, layer.source_time(n, plan.fps), layer.fit, size).map(Arc::new),
        Visual::Still { file } => sources.image(file, layer.fit, size),
        Visual::Text { text } => sources.card(text, scratch, size),
    }
}

/// Pictures drawn, lowest first, over the background: from the highest that hides all below it.
pub fn draw_all(frame: &mut Frame, pics: &[&Pic], bg: [u8; 3]) {
    let from = pics.iter().rposition(|p| frame.covered_by(p));
    if from.is_none() {
        frame.fill(bg);
    }
    for p in &pics[from.unwrap_or(0)..] {
        frame.draw(p);
    }
}

/// Frame `n` of a plan, `size` large. Layers that can't be shown are left out;
/// -> the frame, and what was left out and why.
pub fn frame_at(sources: &Sources, plan: &Plan, n: u64, size: (u32, u32), scratch: &Path) -> (Canvas, Vec<String>) {
    let mut missing = vec![];
    // (each layer's picture is made at once: they're separate ffmpegs)
    let layers: Vec<&Layer> = plan.at(n).collect();
    let pictures: Vec<Result<Arc<Pic>, String>> = std::thread::scope(|s| {
        let made: Vec<_> = layers.iter().map(|l| s.spawn(move || picture(sources, plan, l, n, size, scratch))).collect();
        made.into_iter().map(|m| m.join().unwrap_or_else(|_| Err("decoding failed".into()))).collect()
    });
    let mut shown = vec![];
    for p in pictures {
        match p {
            Ok(p) => shown.push(p),
            Err(e) => missing.push(e),
        }
    }
    let mut frame = Frame::new(size);
    draw_all(&mut frame, &shown.iter().map(|p| &**p).collect::<Vec<_>>(), plan.background);
    (frame.rgba(), missing)
}

/// Frame `n` as a JPEG, as `frame_at` makes it. The same frame looked at again (of the
/// same layers, files unchanged) is kept from before. -> it, and what was left out and why.
pub fn frame_jpeg(sources: &Sources, plan: &Plan, n: u64, size: (u32, u32), scratch: &Path, quality: u8) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut key = format!("{n}|{size:?}|{quality}|{:?}|{}", plan.background, plan.fps);
    for l in plan.at(n) {
        let file = match &l.visual { Visual::Video { file, .. } | Visual::Still { file } => Some(file), Visual::Text { .. } => None };
        let stamp = file.and_then(|f| std::fs::metadata(f).ok()).map(|m| (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
        key.push_str(&format!("|{l:?}{stamp:?}"));
    }
    if let Some(jpeg) = sources.frames.get(&key) {
        return Ok((jpeg.to_vec(), vec![]));
    }
    let (canvas, missing) = frame_at(sources, plan, n, size, scratch);
    let jpeg = canvas.jpeg(quality)?;
    // (what couldn't be shown may be shown next time)
    if missing.is_empty() {
        sources.frames.put(key, Arc::new(jpeg.clone()), jpeg.len());
    }
    Ok((jpeg, missing))
}
