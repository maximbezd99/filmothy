//! What's being made has a placeholder on the board, which can be moved; the image or video takes
//! its place when it arrives.

use super::random_name;
use crate::app::AppState;
use crate::board::{self, Board, GenerationStatus, Place};
use crate::error::Result;
use std::{collections::HashMap, path::{Path, PathBuf}, sync::Mutex};

/// By generation id: the job's board, and its progress in percent.
#[derive(Default)]
pub struct Followed(pub(super) Mutex<HashMap<String, (PathBuf, Option<u32>)>>);

impl Followed {
    pub fn progress(&self, id: &str) -> Option<u32> {
        self.0.lock().unwrap().get(id)?.1
    }

    pub fn board_moved(&self, from: &Path, to: &Path) {
        for (root, _) in self.0.lock().unwrap().values_mut() {
            if root == from {
                *root = to.to_path_buf();
            }
        }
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

impl AppState {
    pub(super) async fn finish_job(&self, id: &str, made: Made) {
        // Held to the end: renaming and deleting boards need it too, so `root` stays right.
        let mut app = self.app.lock().await;
        let Some((root, _)) = self.videos.0.lock().unwrap().remove(id) else { return };
        if !Board::is_board(&root) {
            return;
        }
        let done = self.on_board_in(&mut app, &root, |b| {
            let Some(mut rec) = b.generation(id).cloned() else { return Ok(()) };
            rec.duration_ms = made.ms.unwrap_or_else(|| board::now().saturating_sub(rec.started) * 1000);
            rec.cost = made.cost;
            rec.provider = made.provider.or(rec.provider);
            rec.openrouter_id = made.openrouter_id.or(rec.openrouter_id);
            match made.result {
                Ok(bytes) => {
                    let place = rec.job.take().map(|j| Place {
                        x: Some(j.x), y: Some(j.y), w: Some(j.w), font: None, caption: Some(j.caption),
                        page: b.find_page(&j.page).map(|p| p.id.clone()),
                        zone: None,
                    }).unwrap_or_default();
                    let item = b.add_media(&bytes, &random_name(), place, None)?;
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
            eprintln!("warning: could not save what was generated to {}: {e}", root.display());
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
