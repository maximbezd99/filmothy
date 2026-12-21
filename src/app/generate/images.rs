//! Generating an image and putting it on the board.
//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/image-generation

use super::{RefInput, name_from, name_images, ratio};
use crate::app::{AppState, views::item_value};
use crate::board::{GenRef, Generation, GenerationStatus, Kind, Media, Place};
use crate::error::{Error, Result};
use crate::openrouter::images::{Answer, ImageModel};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, time::Instant};
use utoipa::ToSchema;

/// Used when nothing was picked yet: the first of these that OpenRouter offers.
const DEFAULT_MODELS: &[&str] = &[
    "google/gemini-3.1-flash-image",
    "openai/gpt-image-2",
    "bytedance-seed/seedream-5-0-lite",
];

/// Most reference images one generation can be given (OpenRouter's limit).
const MAX_REFS: usize = 16;

#[derive(Deserialize, ToSchema)]
pub struct GenerateBody {
    /// What to generate.
    pub prompt: String,
    /// OpenRouter model id (see `/api/images/models`). Defaults to the model used last.
    pub model: Option<String>,
    /// Aspect ratio such as `1:1`, `4:3`, `3:4`, `16:9` or `9:16`. Ignored if the model doesn't support it.
    pub aspect_ratio: Option<String>,
    /// Reference images for the model to work from (edit, restyle, combine…),
    /// in order. Only for models whose `max_references` is above 0.
    /// The prompt can point at them as `@Image1`, `@Image2`…
    #[serde(default)]
    pub references: Vec<RefInput>,
    #[serde(flatten)]
    pub place: Place,
}

fn default_model(list: &[ImageModel]) -> Option<String> {
    DEFAULT_MODELS.iter().find(|id| list.iter().any(|m| &m.id == *id)).map(|id| id.to_string())
        .or_else(|| list.first().map(|m| m.id.clone()))
}

/// Whether `model` takes this many references.
fn check_refs(m: &ImageModel, n: u32) -> Result<()> {
    let name = m.name.split_once(": ").map_or(m.name.as_str(), |(_, n)| n);
    let s = |n: u32| if n == 1 { "" } else { "s" };
    if n > 0 && m.max_references == 0 {
        return Err(Error::invalid(format!("{name} doesn't take reference images — choose a model that does, or remove them")));
    }
    if n > m.max_references && m.max_references > 0 {
        return Err(Error::invalid(format!("{name} takes at most {} reference image{}", m.max_references, s(m.max_references))));
    }
    if n < m.min_references {
        return Err(Error::invalid(format!("{name} edits an existing image — attach at least {} reference image{}", m.min_references, s(m.min_references))));
    }
    Ok(())
}

impl AppState {
    /// Generate an image from a prompt and add it to the open board.
    pub async fn generate_image(&self, b: GenerateBody) -> Result<Value> {
        let prompt = b.prompt.trim();
        if prompt.is_empty() {
            return Err(Error::invalid("describe the image to generate"));
        }
        if b.references.len() > MAX_REFS {
            return Err(Error::invalid(format!("at most {MAX_REFS} reference images can be sent")));
        }
        let (key, saved_model, root) = self.image_request(&b).await?;
        let list = self.image_models().await.unwrap_or_default();
        let model = match b.model.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => m.to_string(),
            None => saved_model.filter(|m| list.is_empty() || list.iter().any(|x| &x.id == m))
                .or_else(|| default_model(&list)).ok_or_else(|| Error::invalid("choose a model"))?,
        };
        let found = list.iter().find(|m| m.id == model);
        let aspect = b.aspect_ratio.as_deref().map(str::trim).filter(|a| !a.is_empty() && *a != "auto");
        // Only send an aspect ratio the model takes; others would be rejected.
        let send_aspect = aspect.filter(|a| found.is_none_or(|m| m.aspect_ratios.iter().any(|r| r == a)));
        // (the model takes this many references: checked before preparing them)
        if let Some(m) = found {
            check_refs(m, b.references.len() as u32)?;
        }
        let sent_prompt = name_images(prompt, b.references.len(), |n| format!("Image {n}"))?;
        let (references, data_urls): (Vec<GenRef>, Vec<String>) = self.prepare_refs(&root, &b.references).await?.into_iter().unzip();

        let started = crate::board::now();
        let clock = Instant::now();
        let answer = self.openrouter.generate_image(&key, &model, &sent_prompt, send_aspect, &data_urls).await;
        let record = Generation {
            media: Media::Image, status: GenerationStatus::Ok, prompt: prompt.to_string(), model: model.clone(),
            model_name: found.map(|m| m.name.clone()), aspect_ratio: send_aspect.map(str::to_string),
            started, duration_ms: clock.elapsed().as_millis() as u64, references, ..Default::default()
        };
        self.remember_image_choice(&model, aspect).await;
        self.land_image(&root, record, answer, b.place).await
    }

    /// The key, the model used last and the open board's folder, once it's
    /// known there's room for the image (if it should go in a zone).
    async fn image_request(&self, b: &GenerateBody) -> Result<(String, Option<String>, PathBuf)> {
        let app = self.app.lock().await;
        let board = &app.open.as_ref().ok_or_else(Error::no_board)?.board;
        let w = b.place.w.unwrap_or(Kind::Image.default_width());
        let shape = b.aspect_ratio.as_deref().and_then(ratio).unwrap_or(1.0);
        board.reserve(&b.place, w, w / shape)?;
        Ok((self.require_key(&app.config)?, app.config.generate.model.clone(), board.root().to_path_buf()))
    }

    async fn remember_image_choice(&self, model: &str, aspect: Option<&str>) {
        let mut app = self.app.lock().await;
        app.config.generate.model = Some(model.to_string());
        if let Some(a) = aspect {
            app.config.generate.aspect_ratio = Some(a.to_string());
        }
        app.config.save();
    }

    /// The image (or the failure) goes to the board it was asked for, even if
    /// another board was opened meanwhile.
    async fn land_image(&self, root: &std::path::Path, mut record: Generation, answer: Answer, place: Place) -> Result<Value> {
        (record.cost, record.provider, record.openrouter_id) = (answer.cost, answer.provider, answer.openrouter_id);
        self.on_board(root, |b| {
            let bytes = match answer.image {
                Ok(bytes) => bytes,
                Err(e) => {
                    record.status = GenerationStatus::Failed;
                    record.error = Some(e.msg.clone());
                    b.log_generation(record);
                    return Err(e);
                }
            };
            let w = place.w.unwrap_or(Kind::Image.default_width()).max(20.0);
            let h = imagesize::blob_size(&bytes).map_or(w, |s| w * s.height as f64 / s.width.max(1) as f64);
            let place = b.settle_anyway(place, w, h);   // (it's paid for: never fail now)
            let item = b.add_media(&bytes, &name_from(&record.prompt), place, None)?;
            (record.width, record.height, record.item) = (item.iw, item.ih, Some(item.id.clone()));
            let record = b.log_generation(record);
            b.attach_generation(&item.id, record);
            Ok(item_value(b, b.item(&item.id).unwrap()))
        }).await
    }
}
