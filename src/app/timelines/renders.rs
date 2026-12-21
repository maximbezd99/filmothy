//! Rendering timelines to video files, in the background: each render is a
//! job that can be followed (how far it is) and stopped. A whole timeline's
//! video goes on the board beside it; a part can be kept just as a file, to look at.

use super::AppState;
use super::look::range;
use crate::app::Shared;
use crate::app::views::files_url;
use crate::board::{Place, RENDERS_DIR};
use crate::error::{Error, Result};
use crate::media::render::{Progress, export};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Instant, SystemTime},
};
use utoipa::ToSchema;

/// What to render.
#[derive(Deserialize, ToSchema, Default)]
pub struct RenderBody {
    /// From this time, in seconds (default: the beginning).
    pub from: Option<f64>,
    /// To this time (default: the end).
    pub to: Option<f64>,
    /// At most this wide, in pixels (default: the timeline's own size). Smaller is quicker.
    pub width: Option<u32>,
    /// Put the video on the board, beside the timeline (default: yes for the
    /// whole timeline, no for a part, which is then only a file to look at: see `url`).
    pub add_to_board: Option<bool>,
}

/// A render: how far it is, and what came of it.
#[derive(Serialize, ToSchema, Clone)]
pub struct RenderOut {
    pub id: String,
    /// The timeline's item id.
    pub timeline: String,
    /// `running`, `done`, `failed` or `stopped`.
    pub status: String,
    /// 0 to 1.
    pub progress: f64,
    /// How long the video is, in seconds.
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    /// How long rendering took (so far), in seconds.
    pub took: f64,
    /// How many times faster than it plays it was rendered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
    /// The video's item on the board, once it's there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Where the video is, once it's done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// What couldn't be shown or heard in it.
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct Job {
    out: RenderOut,
    progress: Arc<Progress>,
    started: Instant,
}

/// The renders since the app started.
#[derive(Default)]
pub struct Renders {
    jobs: Mutex<HashMap<String, Job>>,
    made: std::sync::atomic::AtomicU64,
}

impl Renders {
    fn get(&self, id: &str) -> Option<RenderOut> {
        let jobs = self.jobs.lock().unwrap();
        let j = jobs.get(id)?;
        let mut out = j.out.clone();
        if out.status == "running" {
            let (done, total) = (j.progress.done.load(Ordering::Relaxed), j.progress.total.load(Ordering::Relaxed));
            out.progress = if total > 0 { ((done as f64 / total as f64) * 0.97 * 1000.0).round() / 1000.0 } else { 0.0 };
            out.took = round(j.started.elapsed().as_secs_f64());
        }
        Some(out)
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut RenderOut)) {
        if let Some(j) = self.jobs.lock().unwrap().get_mut(id) {
            f(&mut j.out);
            j.out.took = round(j.started.elapsed().as_secs_f64());
        }
    }
}

/// Parts of timelines rendered to look at are kept a day.
fn tidy(dir: &Path) {
    let day = std::time::Duration::from_secs(24 * 3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > day));
        if old && e.path().extension().is_some_and(|x| x == "mp4") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

impl AppState {
    /// Start rendering a timeline (or part of it). -> the render, running.
    pub async fn start_render(self: &Shared, id: &str, b: RenderBody) -> Result<RenderOut> {
        let media = self.media()?.clone();
        let (plan, warnings, root, at) = self.read(|board| {
            let (plan, warnings) = board.timeline_plan(id)?;
            let it = board.item(id).unwrap();
            Ok((plan, warnings, board.root().to_path_buf(), (it.x + it.w + 60.0, it.y, it.page.clone(), it.caption.clone())))
        }).await?;
        let frames = range(&plan, b.from, b.to)?;
        let whole = frames == (0, plan.frames);
        let to_board = b.add_to_board.unwrap_or(whole);
        let size = plan.out_size(b.width.unwrap_or(0));
        let job = format!("r{}", self.renders.made.fetch_add(1, Ordering::Relaxed) + 1);
        let progress = Arc::new(Progress::default());
        let out = RenderOut {
            id: job.clone(), timeline: id.to_string(), status: "running".into(), progress: 0.0,
            seconds: round(plan.time(frames.1 - frames.0)), width: size.0, height: size.1, took: 0.0, speed: None,
            item: None, url: None, warnings, error: None,
        };
        self.renders.jobs.lock().unwrap().insert(job.clone(), Job { out: out.clone(), progress: progress.clone(), started: Instant::now() });
        let s = self.clone();
        tokio::spawn(async move {
            let dir = root.join(RENDERS_DIR);
            tidy(&dir);
            // (named for when it was made too: the same id may come again after a restart)
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
            let file = dir.join(format!("{job}-{now:x}.mp4"));
            let (f, p, scratch) = (file.clone(), progress.clone(), dir.join("tmp"));
            let made = tokio::task::spawn_blocking(move || export(&media, &plan, frames, b.width.unwrap_or(0), &f, &scratch, &p)).await
                .unwrap_or_else(|_| Err("rendering stopped".into()));
            s.finish_render(&job, made, file, root, to_board, at).await;
        });
        Ok(out)
    }

    async fn finish_render(&self, job: &str, made: std::result::Result<Vec<String>, String>, file: PathBuf, root: PathBuf, to_board: bool, (x, y, page, name): (f64, f64, String, String)) {
        let missing = match made {
            Ok(m) => m,
            Err(e) => {
                let stopped = e == "stopped";
                self.renders.update(job, |o| { o.status = if stopped { "stopped" } else { "failed" }.into(); o.error = Some(e) });
                return;
            }
        };
        let rel = format!("{RENDERS_DIR}/{}", file.file_name().unwrap_or_default().to_string_lossy());
        let placed = if to_board {
            let place = Place { x: Some(x), y: Some(y), w: Some(400.0), page: Some(page), caption: Some(name.clone()), ..Default::default() };
            let added = self.write(|b| {
                if b.root() != root {
                    return Err(Error::invalid("another board was opened meanwhile"));
                }
                b.adopt_video(&file, &name, place)
            }).await;
            Some(added)
        } else {
            None
        };
        self.renders.update(job, |o| {
            o.warnings.extend(missing);
            o.speed = (o.took > 0.0).then(|| round(o.seconds / o.took));
            match placed {
                Some(Ok(item)) => { o.url = Some(files_url(&item.file)); o.item = Some(item.id); o.status = "done".into() }
                Some(Err(e)) => { o.status = "failed".into(); o.error = Some(format!("rendered, but couldn't put it on the board: {e}")) }
                None => { o.url = Some(files_url(&rel)); o.status = "done".into() }
            }
            o.progress = if o.status == "done" { 1.0 } else { o.progress };
        });
    }

    /// A render, as it is now.
    pub fn render_status(&self, job: &str) -> Result<RenderOut> {
        self.renders.get(job).ok_or_else(|| Error::not_found(format!("there's no render \"{job}\" (renders are forgotten when the app restarts)")))
    }

    /// Stop a render.
    pub fn stop_render(&self, job: &str) -> Result<RenderOut> {
        let progress = self.renders.jobs.lock().unwrap().get(job).map(|j| j.progress.clone());
        progress.ok_or_else(|| Error::not_found(format!("there's no render \"{job}\"")))?.cancel.store(true, Ordering::Relaxed);
        self.render_status(job)
    }
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
