mod choice;
mod images;
mod jobs;
pub mod keys;
mod refs;
pub mod videos;

pub use images::GenerateBody;
pub use jobs::Followed;
pub use refs::{RefInput, name_images};
pub use videos::{VideoBody, start};

use super::AppState;
use crate::error::Result;
use crate::openrouter::{images::ImageModel, videos::VideoModel};
use std::{sync::Mutex, time::{Duration, Instant}};

const MODELS_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Default)]
pub struct Models {
    images: Mutex<Option<(Instant, Vec<ImageModel>)>>,
    videos: Mutex<Option<(Instant, Vec<VideoModel>)>>,
}

async fn cached<T: Clone>(kept: &Mutex<Option<(Instant, Vec<T>)>>, fetch: impl Future<Output = Result<Vec<T>>>) -> Result<Vec<T>> {
    if let Some((at, list)) = kept.lock().unwrap().as_ref()
        && at.elapsed() < MODELS_TTL {
            return Ok(list.clone());
        }
    let list = fetch.await?;
    *kept.lock().unwrap() = Some((Instant::now(), list.clone()));
    Ok(list)
}

impl AppState {
    pub async fn image_models(&self) -> Result<Vec<ImageModel>> {
        cached(&self.models.images, self.openrouter.image_models()).await
    }

    pub async fn video_models(&self) -> Result<Vec<VideoModel>> {
        cached(&self.models.videos, self.openrouter.video_models()).await
    }
}

pub fn ratio(a: &str) -> Option<f64> {
    let (w, h) = a.split_once(':')?;
    let r = w.parse::<f64>().ok()? / h.parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}
