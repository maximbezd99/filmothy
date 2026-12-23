use super::pic::{Canvas, Frame, Pic};
use super::sources::Sources;
use super::{Layer, Plan, Visual};
use std::{path::Path, sync::Arc, time::SystemTime};

#[derive(Clone, Copy)]
pub struct Drawing<'a> {
    pub sources: &'a Sources,
    pub plan: &'a Plan,
    pub size: (u32, u32),
    pub scratch: &'a Path,
}

impl Drawing<'_> {
    pub fn picture(&self, layer: &Layer, t: f64) -> Result<Arc<Pic>, String> {
        let (sources, size) = (self.sources, self.size);
        match &layer.visual {
            Visual::Video { file, .. } => sources.video_frame(file, t, layer.fit, size).map(Arc::new),
            Visual::Still { file } => sources.image(file, layer.fit, size),
            Visual::Text { text } => sources.card(text, self.scratch, size),
        }
    }
}

pub fn draw_all(frame: &mut Frame, pics: &[&Pic], bg: [u8; 3]) {
    let from = pics.iter().rposition(|p| frame.covered_by(p));
    if from.is_none() {
        frame.fill(bg);
    }
    for p in &pics[from.unwrap_or(0)..] {
        frame.draw(p);
    }
}

/// -> also what couldn't be shown, and why.
pub fn frame_at(sources: &Sources, plan: &Plan, n: u64, size: (u32, u32), scratch: &Path) -> (Canvas, Vec<String>) {
    let mut missing = vec![];
    let d = Drawing { sources, plan, size, scratch };
    let layers: Vec<&Layer> = plan.at(n).collect();
    let pictures: Vec<Result<Arc<Pic>, String>> = std::thread::scope(|s| {
        let made: Vec<_> = layers.iter().map(|l| s.spawn(move || d.picture(l, l.source_time(n, plan.fps)))).collect();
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
    // What couldn't be shown may be next time.
    if missing.is_empty() {
        sources.frames.put(key, Arc::new(jpeg.clone()), jpeg.len());
    }
    Ok((jpeg, missing))
}
