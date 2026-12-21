//! Making a video: a job OpenRouter takes minutes over, paid for once it's
//! started. So the job is kept on the board (`Generation::job`) and followed
//! by a task of its own: it survives closed tabs, other boards being opened,
//! and restarts of the app.
//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/video-generation

pub use super::choice::VideoBody;

use super::choice::{Choice, choose};
use super::{RefInput, name_from, name_images, ratio};
use crate::app::{AppState, Shared};
use crate::board::{self, Board, GenRef, Generation, GenerationStatus, Job, Media, Place, RefRole};
use crate::error::{Error, Result};
use crate::openrouter::videos::{Check, VideoModel, image_name};
use serde_json::{Value, json};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::Mutex};

/// Stop asking after this long (OpenRouter gives up on jobs long before).
const GIVE_UP_SECS: u64 = 24 * 3600;

/// Jobs being followed, by generation id: the board they're for (kept up to
/// date when it's renamed) and how far they are, in percent, if known.
#[derive(Default)]
pub struct Followed(Mutex<HashMap<String, (PathBuf, Option<u32>)>>);

impl Followed {
    pub fn progress(&self, id: &str) -> Option<u32> {
        self.0.lock().unwrap().get(id)?.1
    }

    /// A board's folder was renamed.
    pub fn board_moved(&self, from: &Path, to: &Path) {
        for (root, _) in self.0.lock().unwrap().values_mut() {
            if root == from {
                *root = to.to_path_buf();
            }
        }
    }
}

impl AppState {
    /// Start making a video. Returns its generation record as soon as OpenRouter
    /// has accepted the job; the video lands on the board when it's done.
    pub async fn start_video(self: &Shared, b: VideoBody) -> Result<Generation> {
        let prompt = b.prompt.trim().to_string();
        if prompt.is_empty() {
            return Err(Error::invalid("describe the video to generate"));
        }
        let (saved, root) = self.video_request(&b).await?;
        let list = self.video_models().await?;
        let model = match b.model.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            Some(id) => list.iter().find(|m| m.id == id).ok_or_else(|| {
                let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
                Error::invalid(format!("{id} isn't one of the supported video models: {}", ids.join(", ")))
            })?,
            None => list.iter().find(|m| Some(&m.id) == saved.as_ref()).unwrap_or(&list[0]),
        };
        let key = self.require_key(&self.app.lock().await.config)?;
        // Say what's wrong before preparing the images.
        choose(model, &b, None)?;
        let sent_prompt = name_images(&prompt, b.references.len(), image_name(&model.id))?;
        let (references, urls) = self.video_images(&root, &b).await?;
        let shape = references.iter().find(|r| r.role == Some(RefRole::FirstFrame)).and_then(|r| imagesize::size(root.join(&r.file)).ok())
            .map(|z| z.width as f64 / z.height.max(1) as f64);
        let c = choose(model, &b, shape)?;
        let req = request(model, &sent_prompt, &c, &references, &urls);
        let mut record = Generation {
            media: Media::Video, status: GenerationStatus::Running, prompt, model: model.id.clone(),
            model_name: Some(model.name.clone()), aspect_ratio: c.aspect.clone(), resolution: c.resolution.clone(),
            seconds: c.seconds, audio: c.audio, started: board::now(), references, ..Default::default()
        };
        let sent = self.openrouter.submit_video(&key, &req).await.map(|(id, polling_url)| {
            record.openrouter_id = Some(id);
            polling_url
        });
        self.remember_video_choice(&record, &c).await;
        let w = b.place.w.unwrap_or(board::Kind::Video.default_width()).max(20.0);
        let h = w / c.aspect.as_deref().and_then(ratio).or(shape).unwrap_or(16.0 / 9.0);
        let out = self.log_video(&root, record, &sent, &b.place, (w, h)).await?;
        sent?;
        self.follow(&root, &out);
        Ok(out)
    }

    /// The video model used last and the open board's folder, once it's known
    /// the page exists, and the zone has room.
    async fn video_request(&self, b: &VideoBody) -> Result<(Option<String>, PathBuf)> {
        let app = self.app.lock().await;
        let board = &app.open.as_ref().ok_or_else(Error::no_board)?.board;
        let w = b.place.w.unwrap_or(board::Kind::Video.default_width());
        board.reserve(&b.place, w, w / b.aspect_ratio.as_deref().and_then(ratio).unwrap_or(16.0 / 9.0))?;
        Ok((app.config.generate.video.model.clone(), board.root().to_path_buf()))
    }

    /// The video's images, each with what it's for, and their data URLs.
    async fn video_images(&self, root: &Path, b: &VideoBody) -> Result<(Vec<GenRef>, Vec<String>)> {
        let images: Vec<(RefRole, RefInput)> = b.first_frame.iter().map(|r| (RefRole::FirstFrame, r))
            .chain(b.last_frame.iter().map(|r| (RefRole::LastFrame, r)))
            .chain(b.references.iter().map(|r| (RefRole::Reference, r)))
            .map(|(role, r)| (role, r.clone()))
            .collect();
        let (roles, inputs): (Vec<RefRole>, Vec<RefInput>) = images.into_iter().unzip();
        let mut prepared = self.prepare_refs(root, &inputs).await?;
        for ((r, _), role) in prepared.iter_mut().zip(&roles) {
            r.role = Some(*role);
        }
        Ok(prepared.into_iter().unzip())
    }

    async fn remember_video_choice(&self, record: &Generation, c: &Choice) {
        let mut app = self.app.lock().await;
        let v = &mut app.config.generate.video;
        v.model = Some(record.model.clone());
        v.aspect_ratio = c.aspect.clone().or(v.aspect_ratio.take());
        v.resolution = c.resolution.clone();
        v.duration = c.seconds;
        v.audio = c.audio.or(v.audio);
        app.config.save();
    }

    /// Keep the job on its board, with its place there (or why it failed).
    async fn log_video(&self, root: &Path, mut record: Generation, sent: &Result<String>, place: &Place, (w, h): (f64, f64)) -> Result<Generation> {
        self.on_board(root, |b| {
            match sent {
                Ok(polling_url) => {
                    // (the page may have been deleted meanwhile: the video is paid for, so put it on the first one)
                    let (page, x, y) = b.reserve(&b.settle_anyway(place.clone(), w, h), w, h)
                        .or_else(|_| b.reserve(&Place { page: None, zone: None, ..place.clone() }, w, h))?;
                    let caption = place.caption.clone().unwrap_or_default();
                    record.job = Some(Job { polling_url: polling_url.clone(), x, y, w, h, page, caption });
                }
                Err(e) => {
                    record.status = GenerationStatus::Failed;
                    record.error = Some(e.msg.clone());
                }
            }
            Ok(b.log_generation(record))
        }).await
    }

    /// Pick up the jobs of a board that was just opened (e.g. after a restart).
    pub(crate) fn follow_videos(self: &Shared, b: &Board) {
        for g in b.generations().iter().filter(|g| g.status == GenerationStatus::Running) {
            self.follow(b.root(), g);
        }
    }

    /// Those of the board open when the app starts.
    pub(crate) async fn resume_videos(self: &Shared) {
        let app = self.app.lock().await;
        if let Some(o) = app.open.as_ref() {
            self.follow_videos(&o.board);
        }
    }

    /// Ask about a job now and then until it's done, on a task of its own.
    fn follow(self: &Shared, root: &Path, g: &Generation) {
        let Some(job) = g.job.clone() else { return };
        {
            let mut f = self.videos.0.lock().unwrap();
            if f.contains_key(&g.id) {
                return;
            }
            f.insert(g.id.clone(), (root.to_path_buf(), None));
        }
        let (s, g) = (self.clone(), g.clone());
        tokio::spawn(async move {
            let (result, cost) = s.wait_for(&g, &job).await;
            s.finish_video(&g, result, cost).await;
        });
    }

    /// Ask until the video is there, or it's known it won't be.
    async fn wait_for(&self, g: &Generation, job: &Job) -> (std::result::Result<Vec<u8>, String>, Option<f64>) {
        let poll = self.settings.poll;
        let mut wait = poll;
        loop {
            tokio::time::sleep(wait).await;
            let old = board::now().saturating_sub(g.started) > GIVE_UP_SECS;
            let check = match self.require_key(&self.app.lock().await.config) {
                Ok(key) => self.openrouter.check_video(&key, g.openrouter_id.as_deref().unwrap_or_default(), &job.polling_url).await,
                Err(e) => Check::Trouble(e.msg, None),
            };
            match check {
                Check::Waiting(progress) => {
                    wait = poll;
                    self.set_video_progress(&g.id, progress);
                }
                // Offline, rate limited, OpenRouter down…: the job goes on without us.
                Check::Trouble(..) if !old => {
                    wait = (wait * 2).min(poll * 12);
                    continue;
                }
                Check::Done(bytes, cost) => return (Ok(bytes), cost),
                Check::Failed(msg, cost) | Check::Trouble(msg, cost) => return (Err(msg), cost),
            }
            if old {
                return (Err("this video was never finished".into()), None);
            }
        }
    }

    /// How far a job is, in percent, if it's known.
    pub fn video_progress(&self, id: &str) -> Option<u32> {
        self.videos.progress(id)
    }

    /// How far a job is: pages showing its placeholder hear of it.
    fn set_video_progress(&self, id: &str, progress: Option<u32>) {
        let mut f = self.videos.0.lock().unwrap();
        if let Some(e) = f.get_mut(id).filter(|e| progress.is_some() && e.1 != progress) {
            e.1 = progress;
            self.clock.tick();
        }
    }

    /// Put the finished video (or why there's none) on its board.
    async fn finish_video(&self, g: &Generation, result: std::result::Result<Vec<u8>, String>, cost: Option<f64>) {
        // (renaming and deleting boards need the lock too, so this stays right)
        let mut app = self.app.lock().await;
        let Some((root, _)) = self.videos.0.lock().unwrap().remove(&g.id) else { return };
        if !Board::is_board(&root) {
            return;   // the board was deleted
        }
        let done = self.on_board_in(&mut app, &root, |b| {
            let Some(mut rec) = b.generation(&g.id).cloned() else { return Ok(()) };
            rec.duration_ms = board::now().saturating_sub(rec.started) * 1000;
            rec.cost = cost;
            match result {
                Ok(bytes) => {
                    let place = rec.job.take().map(|j| Place {
                        x: Some(j.x), y: Some(j.y), w: Some(j.w), font: None, caption: Some(j.caption),
                        page: b.find_page(&j.page).map(|p| p.id.clone()),   // (the page may be gone)
                        zone: None,
                    }).unwrap_or_default();
                    let item = b.add_media(&bytes, &name_from(&rec.prompt), place, None)?;
                    rec.status = GenerationStatus::Ok;
                    (rec.width, rec.height, rec.item) = (item.iw, item.ih, Some(item.id.clone()));
                    b.attach_generation(&item.id, rec.clone());
                }
                Err(msg) => {
                    // `job` stays: the board shows what went wrong there, until it's dismissed.
                    rec.status = GenerationStatus::Failed;
                    rec.error = Some(msg);
                }
            }
            b.update_generation(&g.id, |x| *x = rec);
            Ok(())
        });
        if let Err(e) = done {
            eprintln!("warning: could not save a finished video to {}: {e}", root.display());
        }
    }

    /// Take a failed video's placeholder off the board (it stays in the log).
    pub async fn dismiss_video(&self, id: &str) -> Result<()> {
        self.write(|b| b.dismiss_job(id)).await
    }
}

/// What's sent to OpenRouter: the model, the prompt, the choices, the images.
fn request(model: &VideoModel, prompt: &str, c: &Choice, refs: &[GenRef], urls: &[String]) -> Value {
    let mut req = json!({ "model": model.id, "prompt": prompt });
    if let Some(a) = &c.aspect { req["aspect_ratio"] = json!(a); }
    if let Some(r) = &c.resolution { req["resolution"] = json!(r); }
    if let Some(d) = c.seconds { req["duration"] = json!(d); }
    if let Some(a) = c.audio { req["generate_audio"] = json!(a); }
    for (u, r) in urls.iter().zip(refs) {
        let role = r.role.unwrap_or(RefRole::Reference);
        let mut entry = json!({ "type": "image_url", "image_url": { "url": u } });
        let list = if role == RefRole::Reference { "input_references" } else {
            entry["frame_type"] = json!(role);
            "frame_images"
        };
        match req[list].as_array_mut() {
            Some(l) => l.push(entry),
            None => req[list] = json!([entry]),
        }
    }
    req
}
