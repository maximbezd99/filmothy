//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/image-generation

use super::jobs::Made;
use super::{RefInput, name_images, ratio};
use crate::app::{AppState, Shared, Together, random_name, views::item_value};
use crate::board::{Board, nearest, GenRef, Generation, GenerationStatus, Job, Kind, Media, Place};
use crate::error::{Error, Result};
use crate::openrouter::images::{ImageAnswer, ImageModel};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, sync::Arc, time::Instant};
use utoipa::ToSchema;

const DEFAULT_MODELS: &[&str] = &[
    "google/gemini-3.1-flash-image",
    "openai/gpt-image-2",
    "bytedance-seed/seedream-5-0-lite",
];

/// OpenRouter's limit.
const MAX_REFS: usize = 16;
/// The room a caption takes below an image.
const CAPTION: f64 = 30.0;

/// The references of the one asked for last: several at once mostly have the same.
#[derive(Default)]
struct Prepared {
    of: Vec<RefInput>,
    refs: Vec<GenRef>,
    sent: Arc<Vec<String>>,
}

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
    /// `false`: answer right away with the generation's record (`status` is `running`), and
    /// show a placeholder on the board until the image is there. Otherwise the answer is the
    /// new item, once it's made.
    pub wait: Option<bool>,
    /// With `wait: false`: what the placeholder says, instead of the prompt.
    pub title: Option<String>,
    #[serde(flatten)]
    pub place: Place,
}

impl GenerateBody {
    fn aspect(&self) -> Option<&str> {
        self.aspect_ratio.as_deref().map(str::trim).filter(|a| !a.is_empty() && *a != "auto")
    }
}

/// Width by height, of the first of them.
fn shape_of(b: &Board, references: &[RefInput]) -> Option<f64> {
    let first = b.find_item(&references.first()?.item).ok()?;
    Some(first.iw? as f64 / first.ih.filter(|h| *h > 0)? as f64)
}

/// Width by height, if it can be told before it's made: an image made from another keeps its shape, as nearly as the model can.
fn likely_shape(aspect: Option<&str>, reference: Option<f64>, model: Option<&ImageModel>) -> Option<f64> {
    aspect.and_then(ratio).or_else(|| {
        let (is, off) = (reference?, |r: &f64| (r / reference.unwrap_or(1.0)).ln().abs());
        model.into_iter().flat_map(|m| &m.aspect_ratios).filter_map(|r| ratio(r)).min_by(|a, b| off(a).total_cmp(&off(b))).or(Some(is))
    })
}

/// Gives each its spot, all on one page.
fn lay_out(b: &Board, bodies: &mut [GenerateBody], shape: Option<f64>, lay: &Together) -> Result<()> {
    let w = lay.width.unwrap_or(Kind::Image.default_width()).max(20.0);
    // If the model chooses, it may come out tall: a row must not cover the one above.
    let h = w / shape.unwrap_or(2.0 / 3.0);
    let (page, at) = b.free_spots(&lay.to, &vec![(w, h + CAPTION); bodies.len()], lay.columns)?;
    for (body, (x, y)) in bodies.iter_mut().zip(at) {
        body.place = Place { x: Some(x), y: Some(y), w: Some(w), page: Some(page.clone()), caption: body.place.caption.take(), ..Default::default() };
    }
    Ok(())
}

fn default_model(list: &[ImageModel]) -> Option<String> {
    DEFAULT_MODELS.iter().find(|id| list.iter().any(|m| &m.id == *id)).map(|id| id.to_string())
        .or_else(|| list.first().map(|m| m.id.clone()))
}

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

struct Asked {
    key: String,
    prompt: String,
    images: Arc<Vec<String>>,
    shape: Option<f64>,
    record: Generation,
}

/// What's asked for, or else the one used last.
fn model_for(asked: Option<&str>, saved: Option<String>, list: &[ImageModel]) -> Result<String> {
    let there = |id: &str| list.is_empty() || list.iter().any(|m| m.id == id);
    match asked.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) if there(m) => Ok(m.to_string()),
        Some(m) => Err(Error::invalid(format!("there's no image model {m} (closest: {})", nearest(m, list.iter().map(|m| m.id.as_str()), 5).join(", ")))),
        None => saved.filter(|m| there(m)).or_else(|| default_model(list)).ok_or_else(|| Error::invalid("choose a model")),
    }
}

impl AppState {
    pub async fn generate_image(&self, b: GenerateBody) -> Result<Value> {
        let Asked { key, prompt, images, mut record, .. } = self.ask_image(&b, &mut Prepared::default()).await?;
        let clock = Instant::now();
        let answer = self.openrouter.generate_image(&key, &record.model, &prompt, record.aspect_ratio.as_deref(), &images).await;
        record.duration_ms = clock.elapsed().as_millis() as u64;
        self.remember_image_choice(&record.model, b.aspect()).await;
        self.land_image(record, answer, b.place).await
    }

    /// Answers right away: a placeholder is shown till the image takes its place.
    pub async fn start_image(self: &Shared, b: GenerateBody) -> Result<Generation> {
        Ok(self.start_images(vec![b], None).await?.remove(0))
    }

    /// If one of them can't be asked for, none is. `lay`: where they go, in place of what each says.
    pub async fn start_images(self: &Shared, mut bodies: Vec<GenerateBody>, lay: Option<Together>) -> Result<Vec<Generation>> {
        let (mut asked, mut prepared) = (vec![], Prepared::default());
        for b in &bodies {
            asked.push(self.ask_image(b, &mut prepared).await?);
        }
        let Some(first) = asked.first() else { return Ok(vec![]) };
        let shape = first.shape;
        self.remember_image_choice(&first.record.model, bodies[0].aspect()).await;
        // In one go, so that no other call finds the same spots free.
        let sent = self.write(|board| {
            if let Some(lay) = &lay {
                lay_out(board, &mut bodies, shape, lay)?;
            }
            let hold = |(a, b): (Asked, _)| Ok((self.hold_spot(board, a.record, b, a.shape)?, a.key, a.prompt, a.images));
            asked.into_iter().zip(bodies).map(hold).collect::<Result<Vec<_>>>()
        }).await?;
        Ok(sent.into_iter().map(|(g, key, prompt, images)| {
            let (s, asked) = (self.clone(), g.clone());
            tokio::spawn(async move {
                let clock = Instant::now();
                let a = s.openrouter.generate_image(&key, &asked.model, &prompt, asked.aspect_ratio.as_deref(), &images).await;
                let ms = Some(clock.elapsed().as_millis() as u64);
                let made = Made { result: a.image.map_err(|e| e.msg), cost: a.cost, provider: a.provider, openrouter_id: a.openrouter_id, ms };
                s.finish_job(&asked.id, made).await;
            });
            g
        }).collect())
    }

    fn hold_spot(&self, board: &mut Board, mut record: Generation, b: GenerateBody, shape: Option<f64>) -> Result<Generation> {
        let w = b.place.w.unwrap_or(Kind::Image.default_width()).max(20.0);
        let h = w / shape.unwrap_or(1.0);
        let (page, x, y) = board.reserve(&b.place, w, h)?;
        record.status = GenerationStatus::Running;
        record.job = Some(Job { polling_url: String::new(), x, y, w, h, page, caption: b.place.caption.unwrap_or_default(), title: b.title });
        let g = board.log_generation(record);
        // Noted while the board is held: or it would be taken for one that was left.
        self.videos.jobs.lock().unwrap().insert(g.id.clone(), (board.id().to_string(), None));
        Ok(g)
    }

    async fn ask_image(&self, b: &GenerateBody, prepared: &mut Prepared) -> Result<Asked> {
        let prompt = b.prompt.trim();
        if prompt.is_empty() {
            return Err(Error::invalid("describe the image to generate"));
        }
        if b.references.len() > MAX_REFS {
            return Err(Error::invalid(format!("at most {MAX_REFS} reference images can be sent")));
        }
        let (key, saved_model, root, reference) = self.image_request(b).await?;
        let list = self.image_models().await.unwrap_or_default();
        let model = model_for(b.model.as_deref(), saved_model, &list)?;
        let found = list.iter().find(|m| m.id == model);
        // One the model doesn't take would be rejected.
        let aspect = b.aspect().filter(|a| found.is_none_or(|m| m.aspect_ratios.iter().any(|r| r == a)));
        if let Some(m) = found {
            check_refs(m, b.references.len() as u32)?;
        }
        let sent = name_images(prompt, b.references.len(), |n| format!("Image {n}"))?;
        if prepared.of != b.references {
            let (refs, sent): (Vec<GenRef>, Vec<String>) = self.prepare_refs(&root, &b.references).await?.into_iter().unzip();
            *prepared = Prepared { of: b.references.clone(), refs, sent: Arc::new(sent) };
        }
        let record = Generation {
            media: Media::Image, status: GenerationStatus::Ok, prompt: prompt.to_string(), model: model.clone(),
            model_name: found.map(|m| m.name.clone()), aspect_ratio: aspect.map(str::to_string),
            started: crate::board::now(), references: prepared.refs.clone(), ..Default::default()
        };
        Ok(Asked { key, prompt: sent, images: prepared.sent.clone(), shape: likely_shape(aspect, reference, found), record })
    }

    /// The model an image would be made with, if the list of models can be had.
    pub async fn image_model(&self, asked: Option<&str>) -> Result<Option<ImageModel>> {
        let list = self.image_models().await.unwrap_or_default();
        let saved = self.app.lock().await.config.generate.model.clone();
        if list.is_empty() { return Ok(None) }
        let id = model_for(asked, saved, &list)?;
        Ok(list.into_iter().find(|m| m.id == id))
    }

    /// -> the key, the model used last, the board's folder, the shape of the first reference
    async fn image_request(&self, b: &GenerateBody) -> Result<(String, Option<String>, PathBuf, Option<f64>)> {
        let mut app = self.app.lock().await;
        let (key, model) = (self.require_key(&app.config), app.config.generate.model.clone());
        let board = &self.named(&mut app)?.board;
        let w = b.place.w.unwrap_or(Kind::Image.default_width());
        let reference = shape_of(board, &b.references);
        let shape = likely_shape(b.aspect(), reference, None).unwrap_or(1.0);
        // Checked before anything is paid for.
        board.reserve(&b.place, w, w / shape)?;
        Ok((key?, model, board.root().to_path_buf(), reference))
    }

    async fn remember_image_choice(&self, model: &str, aspect: Option<&str>) {
        let mut app = self.app.lock().await;
        app.config.generate.model = Some(model.to_string());
        if let Some(a) = aspect {
            app.config.generate.aspect_ratio = Some(a.to_string());
        }
        app.config.save();
    }

    async fn land_image(&self, mut record: Generation, answer: ImageAnswer, place: Place) -> Result<Value> {
        (record.cost, record.provider, record.openrouter_id) = (answer.cost, answer.provider, answer.openrouter_id);
        self.write(|b| {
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
            // It's paid for: this mustn't fail.
            let place = b.settle_anyway(place, w, h);
            let item = b.add_media(&bytes, &random_name("gen-"), place, None)?;
            (record.width, record.height, record.item) = (item.iw, item.ih, Some(item.id.clone()));
            let record = b.log_generation(record);
            b.attach_generation(&item.id, record);
            Ok(item_value(b, b.item(&item.id).unwrap()))
        }).await
    }
}
