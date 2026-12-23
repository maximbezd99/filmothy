use super::{AppState, range};
use crate::board::{Kind, RENDERS_DIR};
use crate::error::{Error, Result};
use crate::media::render::{Canvas, Fit, Layer, Plan, Sources, Visual, frame_at, frame_jpeg};
use serde::Deserialize;
use std::{path::PathBuf, sync::Arc};
use utoipa::IntoParams;

/// How finely a video is looked at.
const FPS: u32 = 30;

/// Which frames to put on a sheet.
#[derive(Deserialize, IntoParams, Default)]
#[into_params(parameter_in = Query)]
pub struct FramesQuery {
    /// From this time (seconds; default 0).
    pub from: Option<f64>,
    /// To this time (default: the end).
    pub to: Option<f64>,
    /// How many frames, evenly spread (default 8, at most 48).
    pub count: Option<u32>,
    /// Or exactly these times, comma-separated (e.g. `0,1.5,3`).
    pub times: Option<String>,
    /// Width of each frame in pixels (default 320, at most 960).
    pub width: Option<u32>,
}

impl AppState {
    /// `width` 0 is the full size. -> a JPEG, and warnings.
    pub async fn timeline_frame(&self, id: &str, t: f64, width: u32) -> Result<(Vec<u8>, Vec<String>)> {
        let media = self.media()?.clone();
        let (plan, mut warnings, scratch) = self.plan_for(id).await?;
        if !t.is_finite() || t < 0.0 {
            return Err(Error::invalid("t is a time in seconds, 0 or more"));
        }
        let mut n = plan.frame_showing(t);
        if n >= plan.frames && plan.frames > 0 {
            warnings.push(format!("{t} s is past the end ({:.3} s): this is the last frame", plan.time(plan.frames)));
            n = plan.frames - 1;
        }
        let size = plan.size(width.min(3840));
        tokio::task::spawn_blocking(move || {
            let (jpeg, missing) = frame_jpeg(&media, &plan, n, size, &scratch, 88).map_err(Error::internal)?;
            warnings.extend(missing);
            Ok((jpeg, warnings))
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }

    /// -> a JPEG, the times on it, and warnings.
    pub async fn timeline_frames(&self, id: &str, q: FramesQuery) -> Result<(Vec<u8>, Vec<f64>, Vec<String>)> {
        let media = self.media()?.clone();
        let (plan, warnings, scratch) = self.plan_for(id).await?;
        let times = sheet_times(&plan, &q)?;
        let shown = times.clone();
        let (jpeg, more) = frames_sheet(media, plan, times, q.width.unwrap_or(320).clamp(64, 960), scratch).await?;
        Ok((jpeg, shown, warnings.into_iter().chain(more).collect()))
    }

    /// A video at these moments, in seconds. -> a JPEG, and what went wrong.
    pub async fn video_at(&self, id: &str, times: Vec<f64>) -> Result<(Vec<u8>, Vec<String>)> {
        let media = self.media()?.clone();
        let (plan, scratch) = self.read(|b| {
            let i = b.find_item(id)?;
            let (Kind::Video, Some(seconds), Some(width), Some(height)) = (i.kind, i.seconds, i.iw, i.ih) else {
                return Err(Error::invalid(match i.kind {
                    Kind::Video => format!("{} is a video the server can't read", b.call(i)),
                    _ => format!("`times` is for a video, and {} isn't one", b.call(i)),
                }));
            };
            if times.is_empty() || times.len() > 48 || times.iter().any(|t| !(0.0..=seconds).contains(t)) {
                return Err(Error::invalid(format!("{} is {seconds:.2} s long: `times` are up to 48 moments in it", b.call(i))));
            }
            let frames = ((seconds * FPS as f64).floor() as u64).max(1);
            let visual = Visual::Video { file: b.root().join(&i.file), from: 0.0 };
            let layers = vec![Layer { start: 0, frames, visual, fit: Fit::Contain }];
            Ok((Plan { width, height, fps: FPS, background: [0; 3], frames, layers, sounds: vec![] }, b.root().join(RENDERS_DIR).join("tmp")))
        }).await?;
        let width = match times.len() { 1 => 960, 2..=4 => 640, 5..=12 => 400, _ => 320 };
        frames_sheet(media, plan, times, width, scratch).await
    }
}

async fn frames_sheet(media: Arc<Sources>, plan: Plan, times: Vec<f64>, width: u32, scratch: PathBuf) -> Result<(Vec<u8>, Vec<String>)> {
    let size = plan.size(width);
    tokio::task::spawn_blocking(move || {
            let tiles: Vec<(Canvas, Vec<String>)> = std::thread::scope(|s| {
                let made: Vec<_> = times.chunks(6).map(|part| {
                    let (media, plan, scratch) = (&media, &plan, &scratch);
                    let last = plan.frames.saturating_sub(1);
                    s.spawn(move || part.iter().map(|t| frame_at(media, plan, plan.frame_showing(*t).min(last), size, scratch)).collect::<Vec<_>>())
                }).collect();
                made.into_iter().flat_map(|m| m.join().unwrap_or_default()).collect()
            });
            let mut warnings: Vec<String> = tiles.iter().flat_map(|t| t.1.clone()).collect();
            warnings.sort();
            warnings.dedup();
            let sheet = sheet(&tiles.into_iter().map(|t| t.0).collect::<Vec<_>>(), size);
            Ok((sheet.jpeg(85).map_err(Error::internal)?, warnings))
        }).await.map_err(|e| Error::internal(e.to_string()))?
}

fn sheet_times(plan: &Plan, q: &FramesQuery) -> Result<Vec<f64>> {
    if let Some(list) = q.times.as_deref().filter(|t| !t.trim().is_empty()) {
        let times: Vec<f64> = list.split(',').map(|t| t.trim().parse::<f64>()).collect::<std::result::Result<_, _>>()
            .map_err(|_| Error::invalid("times are seconds, comma-separated: e.g. 0,1.5,3"))?;
        if times.len() > 48 || times.iter().any(|t| !t.is_finite() || *t < 0.0) {
            return Err(Error::invalid("at most 48 times, each 0 or more"));
        }
        return Ok(times);
    }
    let (a, b) = range(plan, q.from, q.to)?;
    let count = q.count.unwrap_or(8).clamp(1, 48) as f64;
    let (a, b) = (plan.time(a), plan.time(b));
    Ok((0..count as usize).map(|i| plan.time(plan.frame_showing(a + (i as f64 + 0.5) * (b - a) / count))).collect())
}

/// As many tiles across as make a sheet of about 4:3.
fn sheet(tiles: &[Canvas], (w, h): (u32, u32)) -> Canvas {
    let n = tiles.len().max(1) as u32;
    let cols = (1..=n).find(|c| (c * w) as f64 >= 1.3 * (n.div_ceil(*c) * h) as f64).unwrap_or(n).min(8);
    let rows = n.div_ceil(cols);
    let gap = 4;
    let size = (cols * w + (cols + 1) * gap, rows * h + (rows + 1) * gap);
    let mut out = Canvas::new(size, [40, 40, 40]);
    for (i, t) in tiles.iter().enumerate() {
        let (x0, y0) = (gap + (i as u32 % cols) * (w + gap), gap + (i as u32 / cols) * (h + gap));
        for y in 0..h {
            let from = (y * w * 4) as usize;
            let to = (((y0 + y) * size.0 + x0) * 4) as usize;
            out.px[to..to + (w * 4) as usize].copy_from_slice(&t.px[from..from + (w * 4) as usize]);
        }
    }
    out
}
