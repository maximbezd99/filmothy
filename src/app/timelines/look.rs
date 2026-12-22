//! Seeing and hearing a timeline without exporting it: one frame, a sheet of
//! frames, how loud it is along the way, and a text clip's title card (the page
//! shows that same card in its preview).

use super::AppState;
use crate::error::{Error, Result};
use crate::media::render::{Canvas, Levels, Plan, frame_at, frame_jpeg, levels, mix, text_card};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use utoipa::{IntoParams, ToSchema};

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

/// How loud a timeline is along the way.
#[derive(Serialize, ToSchema)]
pub struct LevelsOut {
    /// Seconds each stretch is long.
    pub step: f64,
    #[schema(value_type = Vec<Object>)]
    pub levels: Vec<Levels>,
    /// The loudest moment, in dB below full scale (about -0.2 at most: louder would be turned down there).
    pub peak_db: f64,
    /// What couldn't be heard, and why.
    pub warnings: Vec<String>,
}

impl AppState {
    /// A timeline's plan, and where scratch files for it go.
    pub(super) async fn plan_for(&self, id: &str) -> Result<(Plan, Vec<String>, PathBuf)> {
        self.read(|b| {
            let (plan, warnings) = b.timeline_plan(id)?;
            Ok((plan, warnings, b.root().join(crate::board::RENDERS_DIR).join("tmp")))
        }).await
    }

    /// The frame at `t` seconds, `width` wide at most (0: full size), as a JPEG.
    /// -> it, and what's left out of it.
    pub async fn timeline_frame(&self, id: &str, t: f64, width: u32) -> Result<(Vec<u8>, Vec<String>)> {
        let media = self.media()?.clone();
        let (plan, mut warnings, scratch) = self.plan_for(id).await?;
        if !t.is_finite() || t < 0.0 {
            return Err(Error::invalid("t is a time in seconds, 0 or more"));
        }
        let mut n = plan.frame(t);
        if n >= plan.frames && plan.frames > 0 {
            warnings.push(format!("{t} s is past the end ({:.3} s): this is the last frame", plan.time(plan.frames)));
            n = plan.frames - 1;
        }
        let size = plan.out_size(width.min(3840));
        tokio::task::spawn_blocking(move || {
            let (jpeg, missing) = frame_jpeg(&media, &plan, n, size, &scratch, 88).map_err(Error::internal)?;
            warnings.extend(missing);
            Ok((jpeg, warnings))
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }

    /// Several frames on one sheet (left to right, then down), as a JPEG.
    /// -> it, the times shown, and what's left out.
    pub async fn timeline_frames(&self, id: &str, q: FramesQuery) -> Result<(Vec<u8>, Vec<f64>, Vec<String>)> {
        let media = self.media()?.clone();
        let (plan, warnings, scratch) = self.plan_for(id).await?;
        let times = sheet_times(&plan, &q)?;
        let size = plan.out_size(q.width.unwrap_or(320).clamp(64, 960));
        let shown = times.clone();
        tokio::task::spawn_blocking(move || {
            let tiles: Vec<(Canvas, Vec<String>)> = std::thread::scope(|s| {
                let made: Vec<_> = times.chunks(6).map(|part| {
                    let (media, plan, scratch) = (&media, &plan, &scratch);
                    s.spawn(move || part.iter().map(|t| frame_at(media, plan, plan.frame(*t).min(plan.frames.saturating_sub(1)), size, scratch)).collect::<Vec<_>>())
                }).collect();
                made.into_iter().flat_map(|m| m.join().unwrap_or_default()).collect()
            });
            let mut warnings = warnings;
            warnings.extend(tiles.iter().flat_map(|t| t.1.clone()));
            warnings.sort();
            warnings.dedup();
            let sheet = sheet(&tiles.into_iter().map(|t| t.0).collect::<Vec<_>>(), size);
            Ok((sheet.jpeg(85).map_err(Error::internal)?, shown, warnings))
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }

    /// How loud the timeline is, every `step` seconds from `from` to `to`.
    pub async fn timeline_levels(&self, id: &str, from: Option<f64>, to: Option<f64>, step: Option<f64>) -> Result<LevelsOut> {
        let media = self.media()?.clone();
        let (plan, warnings, _) = self.plan_for(id).await?;
        let (a, b) = range(&plan, from, to)?;
        let step = step.unwrap_or(0.5).clamp(0.05, 60.0);
        tokio::task::spawn_blocking(move || {
            let (samples, missing) = mix(&media, &plan, a, b);
            let lv = levels(&samples, plan.time(a), step);
            let peak_db = lv.iter().map(|l| l.peak_db).fold(-90.0, f64::max);
            let mut warnings = warnings;
            warnings.extend(missing);
            if peak_db >= 20.0 * (crate::media::render::Limiter::CEILING as f64).log10() - 0.05 {
                warnings.push("it's so loud in places that it's turned down there (so as not to go past full scale): turn some volumes down".into());
            }
            if peak_db <= -60.0 {
                warnings.push("it's silent there".into());
            }
            Ok(LevelsOut { step, levels: lv, peak_db, warnings })
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }

    /// A text clip's card (see-through PNG), `width` wide: as it's rendered.
    pub async fn title_card(&self, id: &str, clip: &str, width: u32) -> Result<Vec<u8>> {
        let media = self.media()?.clone();
        let (text, w, h, scratch) = self.read(|b| {
            let (_, tl) = b.timeline(id)?;
            let (t, c) = tl.clip(clip).ok_or_else(|| Error::not_found(format!("there's no clip \"{clip}\"")))?;
            let c = &tl.tracks[t].clips[c];
            let it = b.clip_item(&c.item, &c.file).filter(|i| i.kind == crate::board::Kind::Text)
                .ok_or_else(|| Error::invalid(format!("clip {clip} isn't a text")))?;
            Ok((b.read_text(it).to_string(), tl.width, tl.height, b.root().join(crate::board::RENDERS_DIR).join("tmp")))
        }).await?;
        let w2 = width.clamp(64, w) & !1;
        let size = (w2, ((h as f64 * w2 as f64 / w as f64).round() as u32).max(2) & !1);
        tokio::task::spawn_blocking(move || {
            let px = text_card(&media.ff, &text, &scratch, size).map_err(Error::internal)?;
            let mut out = vec![];
            image::codecs::png::PngEncoder::new(&mut out)
                .write_image(&px, size.0, size.1, image::ExtendedColorType::Rgba8).map_err(|e| Error::internal(e.to_string()))?;
            Ok(out)
        }).await.map_err(|e| Error::internal(e.to_string()))?
    }
}

use image::ImageEncoder;

/// The frames `from` to `to` seconds cover.
pub fn range(plan: &Plan, from: Option<f64>, to: Option<f64>) -> Result<(u64, u64)> {
    let a = plan.frame(from.unwrap_or(0.0).max(0.0));
    let b = to.map_or(plan.frames, |t| plan.frame(t).min(plan.frames));
    if plan.frames == 0 {
        return Err(Error::invalid("the timeline is empty"));
    }
    if b <= a {
        return Err(Error::invalid(format!("from must be before to, within the timeline (0 to {:.3} s)", plan.time(plan.frames))));
    }
    Ok((a, b))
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
    Ok((0..count as usize).map(|i| plan.time(plan.frame(a + (i as f64 + 0.5) * (b - a) / count))).collect())
}

/// Tiles in rows (as many across as fit a sheet of about 4:3), on gray.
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
