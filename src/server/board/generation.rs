use super::{Board, ItemPatch};
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum GenerationStatus {
    #[default]
    Ok,
    Failed,
    /// Still being made (videos: they take minutes).
    Running,
}

/// What a generation makes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Media {
    #[default]
    Image,
    Video,
}

impl Media {
    fn is_image(&self) -> bool {
        *self == Media::Image
    }
}

/// Where an image or video that's being made goes on the board. Kept on its generation
/// until it arrives (or, if it failed, until that's dismissed), and shown on
/// the board as a placeholder.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Job {
    /// Where OpenRouter reports on the job (videos only: an image comes with the answer).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub polling_url: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub page: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub caption: String,
    /// What to call it meanwhile, instead of showing the prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// A reference image given to a generation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct GenRef {
    /// The copy that was sent, relative to the board folder (e.g. `.refs/1a2b….jpg`).
    pub file: String,
    /// The board item it came from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The link it was downloaded from (only in older records: now they all
    /// come from the board).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// For videos: what the image was used as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<RefRole>,
}

/// What a video does with an image it's given.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RefRole {
    /// The video starts on exactly this image.
    FirstFrame,
    /// The video ends on exactly this image.
    LastFrame,
    /// Guides what the video looks like: a character, an object, a style.
    Reference,
}

/// One generation: kept in the board's generation log, and on the image or
/// video it produced.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default, ToSchema)]
pub struct Generation {
    pub id: String,
    /// `image` (left out) or `video`.
    #[serde(default, skip_serializing_if = "Media::is_image")]
    pub media: Media,
    pub status: GenerationStatus,
    pub prompt: String,
    /// OpenRouter model id.
    pub model: String,
    /// The model's display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    /// Videos: the resolution asked for, e.g. `720p`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// Videos: the length asked for, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u32>,
    /// Videos: whether it was asked for with sound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<bool>,
    /// When it was started (Unix seconds).
    pub started: u64,
    /// How long it took, in milliseconds.
    pub duration_ms: u64,
    /// What OpenRouter charged, in US dollars (when reported).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// The provider that ran the model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// OpenRouter's id for the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_id: Option<String>,
    /// Pixel size of the result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The item it produced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The width it was to have on the board, if it came out taller than its place and was made narrower, to cover nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub narrowed_from: Option<f64>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Reference images the model was given, in order. Each is a copy kept in
    /// the board's `.refs` folder, so the record stays whole even if the
    /// original is deleted. For a video: its first frame, then its last frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<GenRef>,
    /// While it's being made (or failed and not dismissed): its place on the board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<Job>,
}

impl Board {
    pub fn generations(&self) -> &[Generation] {
        &self.index.generations
    }

    pub fn generation(&self, id: &str) -> Option<&Generation> {
        self.index.generations.iter().find(|g| g.id == id)
    }

    pub fn log_generation(&mut self, mut g: Generation) -> Generation {
        if g.id.is_empty() {
            g.id = self.new_id();
        }
        self.index.generations.push(g.clone());
        self.changed_board();
        g
    }

    pub fn update_generation(&mut self, id: &str, f: impl FnOnce(&mut Generation)) -> bool {
        let Some(g) = self.index.generations.iter_mut().find(|g| g.id == id) else { return false };
        f(g);
        self.changed_board();
        true
    }

    pub fn attach_generation(&mut self, item: &str, g: Generation) {
        if let Some(it) = self.item_mut(item) {
            it.generation = Some(g);
            self.changed(item);
        }
    }

    /// The placeholder, or what has taken its place by now.
    pub fn move_job(&mut self, id: &str, x: Option<f64>, y: Option<f64>, w: Option<f64>) -> Result<()> {
        let g = self.index.generations.iter_mut().find(|g| g.id == id).ok_or_else(|| Error::not_found("no such generation"))?;
        if let Some(j) = &mut g.job {
            let w = w.unwrap_or(j.w).max(20.0);
            (j.x, j.y, j.h, j.w) = (x.unwrap_or(j.x), y.unwrap_or(j.y), j.h * w / j.w, w);
            self.changed_board();
            return Ok(());
        }
        let item = g.item.clone().ok_or_else(|| Error::not_found("it's not on the board any more"))?;
        self.update(&item, ItemPatch { x, y, w, ..Default::default() }).map(|_| ())
    }

    pub fn dismiss_job(&mut self, id: &str) -> Result<()> {
        let g = self.index.generations.iter_mut().find(|g| g.id == id).ok_or_else(|| Error::not_found("no such generation"))?;
        if g.status == GenerationStatus::Running {
            return Err(Error::invalid("it's still being made, and it can't be cancelled"));
        }
        if g.job.take().is_some() {
            self.changed_board();
        }
        Ok(())
    }
}
