//! Putting a frame together: each layer's picture over the ones below it.

use super::sources::Sources;
use super::{Layer, Plan, Visual};
use std::{path::Path, sync::Arc};

/// Pixels looked at together: a run that's all opaque is copied, all clear skipped.
const RUN: usize = 32;

/// A frame being put together: RGBA, opaque.
pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Canvas {
    /// Just the background.
    pub fn new((w, h): (u32, u32), bg: [u8; 3]) -> Canvas {
        let mut px = Vec::with_capacity(w as usize * h as usize * 4);
        for _ in 0..w as usize * h as usize {
            px.extend_from_slice(&[bg[0], bg[1], bg[2], 255]);
        }
        Canvas { w, h, px }
    }

    /// Back to just the background.
    pub fn clear(&mut self, bg: [u8; 3]) {
        let row: Vec<u8> = (0..self.w).flat_map(|_| [bg[0], bg[1], bg[2], 255]).collect();
        for r in self.px.chunks_exact_mut(row.len()) {
            r.copy_from_slice(&row);
        }
    }

    /// The background with a picture over it (in one go: `clear`, then `over`).
    pub fn base(&mut self, top: &[u8], bg: [u8; 3]) {
        self.bands(top, move |d, t| {
            for (d, s) in d.chunks_mut(4 * RUN).zip(t.chunks(4 * RUN)) {
                if s.iter().skip(3).step_by(4).all(|&a| a == 255) {
                    d.copy_from_slice(s);
                    continue;
                }
                d.as_chunks_mut::<4>().0.fill([bg[0], bg[1], bg[2], 255]);
                over(d, s);
            }
        });
    }

    /// Draw a picture of the same size (RGBA, not premultiplied) over it.
    pub fn over(&mut self, top: &[u8]) {
        self.bands(top, over);
    }

    /// `f(part of the canvas, the same part of top)`, in bands side by side.
    fn bands(&mut self, top: &[u8], f: impl Fn(&mut [u8], &[u8]) + Copy + Send) {
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
        let band = (self.px.len() / threads / (4 * RUN) + 1) * 4 * RUN;
        std::thread::scope(|s| {
            for (d, t) in self.px.chunks_mut(band).zip(top.chunks(band)) {
                s.spawn(move || f(d, t));
            }
        });
    }

    /// As YUV 4:2:0 (BT.709, limited range: what's encoded), into `out`.
    pub fn yuv420(&self, out: &mut Vec<u8>) {
        super::color::rgba_to_yuv420(&self.px, (self.w as usize, self.h as usize), out);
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

/// `top` over `dest` (both RGBA, the same length).
fn over(dest: &mut [u8], top: &[u8]) {
    for (d, s) in dest.chunks_mut(4 * RUN).zip(top.chunks(4 * RUN)) {
        let alphas = s.iter().skip(3).step_by(4);
        if alphas.clone().all(|&a| a == 255) {
            d.copy_from_slice(s);
            continue;
        }
        if alphas.clone().all(|&a| a == 0) {
            continue;
        }
        for (d, s) in d.as_chunks_mut::<4>().0.iter_mut().zip(s.as_chunks::<4>().0) {
            match s[3] {
                0 => {}
                255 => d[..3].copy_from_slice(&s[..3]),
                a => {
                    let (a, b) = (a as u32, 255 - a as u32);
                    for i in 0..3 {
                        d[i] = ((s[i] as u32 * a + d[i] as u32 * b + 127) / 255) as u8;
                    }
                }
            }
        }
    }
}

/// A layer's picture at frame `n`, fitted to `size`.
pub fn picture(sources: &Sources, plan: &Plan, layer: &Layer, n: u64, size: (u32, u32), scratch: &Path) -> Result<Arc<Vec<u8>>, String> {
    match &layer.visual {
        Visual::Video { file, .. } => sources.video_frame(file, layer.source_time(n, plan.fps), layer.fit, size).map(Arc::new),
        Visual::Still { file } => sources.image(file, layer.fit, size),
        Visual::Text { text } => sources.card(text, scratch, size),
    }
}

/// Frame `n` of a plan, `size` large. Layers that can't be shown are left out;
/// -> the frame, and what was left out and why.
pub fn frame_at(sources: &Sources, plan: &Plan, n: u64, size: (u32, u32), scratch: &Path) -> (Canvas, Vec<String>) {
    let mut canvas = Canvas::new(size, plan.background);
    let mut missing = vec![];
    // (each layer's picture is made at once: they're separate ffmpegs)
    let layers: Vec<&Layer> = plan.at(n).collect();
    let pictures: Vec<Result<Arc<Vec<u8>>, String>> = std::thread::scope(|s| {
        let made: Vec<_> = layers.iter().map(|l| s.spawn(move || picture(sources, plan, l, n, size, scratch))).collect();
        made.into_iter().map(|m| m.join().unwrap_or_else(|_| Err("decoding failed".into()))).collect()
    });
    for p in pictures {
        match p {
            Ok(p) => canvas.over(&p),
            Err(e) => missing.push(e),
        }
    }
    (canvas, missing)
}
