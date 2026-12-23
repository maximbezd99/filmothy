//! What's being made has a placeholder on the board, which can be moved; the image or video takes
//! its place when it arrives.

use crate::app::{AppState, random_name};
use crate::board::{self, Board, GenerationStatus, Job, Place};
use crate::error::Result;
use std::{collections::HashMap, sync::Mutex};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Followed {
    /// By generation id: the id of the job's board, and its progress in percent.
    pub(super) jobs: Mutex<HashMap<String, (String, Option<u32>)>>,
    pub(super) wake: Notify,
}

impl Followed {
    /// A board was read: jobs may have been going on when it was last let go of.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn progress(&self, id: &str) -> Option<u32> {
        self.jobs.lock().unwrap().get(id)?.1
    }
}

pub(super) struct Made {
    pub result: std::result::Result<Vec<u8>, String>,
    pub cost: Option<f64>,
    pub provider: Option<String>,
    pub openrouter_id: Option<String>,
    pub ms: Option<u64>,
}

impl Default for Made {
    fn default() -> Made {
        Made { result: Err(String::new()), cost: None, provider: None, openrouter_id: None, ms: None }
    }
}

fn width_for(b: &Board, j: &Job, made: &[u8]) -> f64 {
    let Ok(size) = imagesize::blob_size(made) else { return j.w };
    b.width_in(j, size.width.max(1) as f64 / size.height.max(1) as f64)
}

impl AppState {
    pub(super) async fn finish_job(&self, id: &str, made: Made) {
        let mut app = self.app.lock().await;
        let Some((board, _)) = self.videos.jobs.lock().unwrap().remove(id) else { return };
        // It may have been deleted meanwhile.
        if self.library.root_of(&board).is_err() {
            return;
        }
        let done = self.on_board_in(&mut app, &board, |b| {
            let Some(mut rec) = b.generation(id).cloned() else { return Ok(()) };
            rec.duration_ms = made.ms.unwrap_or_else(|| board::now().saturating_sub(rec.started) * 1000);
            rec.cost = made.cost;
            rec.provider = made.provider.or(rec.provider);
            rec.openrouter_id = made.openrouter_id.or(rec.openrouter_id);
            match made.result {
                Ok(bytes) => {
                    let place = rec.job.take().map(|j| {
                        let w = width_for(b, &j, &bytes);
                        rec.narrowed_from = (w < j.w).then_some(j.w);
                        let page = b.find_page(&j.page).map(|p| p.id.clone());
                        Place { x: Some(j.x), y: Some(j.y), w: Some(w), caption: Some(j.caption), page, ..Default::default() }
                    }).unwrap_or_default();
                    let item = b.add_media(&bytes, &random_name("gen-"), place, None)?;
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
            b.update_generation(id, |x| *x = rec);
            Ok(())
        });
        if let Err(e) = done {
            eprintln!("warning: could not save what was generated to the board {board}: {e}");
        }
    }

    pub async fn dismiss_job(&self, id: &str) -> Result<()> {
        self.write(|b| b.dismiss_job(id)).await
    }

    /// The placeholder, or what has taken its place by now.
    pub async fn move_job(&self, id: &str, x: Option<f64>, y: Option<f64>, w: Option<f64>) -> Result<()> {
        self.write(|b| b.move_job(id, x, y, w)).await
    }
}
