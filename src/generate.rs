//! Generating images with OpenRouter's Images API (videos: see `video.rs`).
//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/image-generation
//!
//! The API key is kept in the app's config file (or read from the
//! OPENROUTER_API_KEY environment variable). Images land on the open board
//! like any other image, and remember the prompt and model they came from.

use crate::board::{Board, GenRef, Generation, GenerationStatus, Kind, Media, Place};
use crate::ops::{self, ApiError, AppState, ErrorOut, ItemOut, OpResult, Shared, bad};
use axum::{Json, extract::State, http::StatusCode};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use crate::board::display_path;
use crate::config::{Config, write_private};
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use utoipa::ToSchema;

const API_URL: &str = "https://openrouter.ai/api/v1";
const ENV_KEY: &str = "OPENROUTER_API_KEY";

/// OpenRouter's API, or another address set with OPENROUTER_BASE_URL (e.g. a proxy).
pub fn api() -> String {
    std::env::var("OPENROUTER_BASE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .unwrap_or_else(|| API_URL.to_string())
}
/// Used when nothing was picked yet: the first of these that OpenRouter offers.
const DEFAULT_MODELS: &[&str] = &[
    "google/gemini-3.1-flash-image",
    "openai/gpt-image-2",
    "bytedance-seed/seedream-5-0-lite",
];
pub const MODELS_TTL: Duration = Duration::from_secs(15 * 60);
/// Generation can take a while (minutes for the slowest models).
const GENERATE_TIMEOUT: Duration = Duration::from_secs(300);

/// An image model offered by OpenRouter.
#[derive(Serialize, Clone, ToSchema)]
pub struct ImageModel {
    /// Model id, e.g. `google/gemini-3.1-flash-image`.
    pub id: String,
    /// Display name, e.g. "Google: Nano Banana 2 (Gemini 3.1 Flash Image)".
    pub name: String,
    pub description: String,
    /// Aspect ratios the model accepts (empty: the model picks the shape).
    pub aspect_ratios: Vec<String>,
    /// When the model was added to OpenRouter (Unix seconds).
    pub created: u64,
    /// What one image costs, from the cheapest provider (when known).
    pub price: Option<ImagePrice>,
    /// How many reference images the model accepts (0: none).
    pub max_references: u32,
    /// How many it needs: 1 or more for models that edit an existing image.
    pub min_references: u32,
}

/// The price of one image.
#[derive(Serialize, Clone, ToSchema)]
pub struct ImagePrice {
    /// US dollars for one image at the model's default size.
    pub per_image: f64,
    /// True when the model is billed by token or megapixel, so `per_image`
    /// is an estimate for a typical ~1 megapixel image.
    pub estimated: bool,
    /// How OpenRouter bills it: `image`, `megapixel`, `token` or `request`.
    pub unit: String,
    /// US dollars per unit.
    pub unit_cost: f64,
    /// True when the price depends on size or quality; `per_image` is then
    /// the lowest tier ("from").
    pub varies: bool,
}

/// Output tokens for a typical ~1 megapixel image, for models billed by token.
fn tokens_per_image(model: &str) -> f64 {
    if model.starts_with("openai/") { 4160.0 } else { 1290.0 }
}

/// The cheapest price for one image across the model's providers. Prices
/// without a size/quality tier win; otherwise the lowest tier, marked `varies`.
fn price_from_endpoints(model: &str, body: &Value) -> Option<ImagePrice> {
    let entries: Vec<&Value> = body["endpoints"]
        .as_array()?
        .iter()
        .flat_map(|e| e["pricing"].as_array().into_iter().flatten())
        .filter(|p| p["billable"] == "output_image")
        .collect();
    let has_variant = |p: &&Value| p.get("variant").is_some_and(|v| !v.is_null());
    let plain: Vec<&Value> = entries.iter().copied().filter(|p| !has_variant(p)).collect();
    let varies = plain.is_empty();
    let pool = if varies { entries } else { plain };
    pool.into_iter()
        .filter_map(|p| {
            let unit = p["unit"].as_str()?.to_string();
            let unit_cost = p["cost_usd"].as_f64()?;
            let (per_image, estimated) = match unit.as_str() {
                "image" | "request" => (unit_cost, false),
                "megapixel" => (unit_cost * 1.05, true),
                "token" => (unit_cost * tokens_per_image(model), true),
                _ => return None,
            };
            Some(ImagePrice { per_image, estimated, unit, unit_cost, varies })
        })
        .min_by(|a, b| a.per_image.total_cmp(&b.per_image))
}

/// Look up prices for all models at once (each model's endpoints are a separate request).
async fn fill_prices(s: &AppState, list: &mut [ImageModel]) {
    let limit = std::sync::Arc::new(tokio::sync::Semaphore::new(12));
    let mut tasks = tokio::task::JoinSet::new();
    for (i, m) in list.iter().enumerate() {
        let (http, id, limit) = (s.http.clone(), m.id.clone(), limit.clone());
        tasks.spawn(async move {
            let _permit = limit.acquire().await.ok()?;
            let body: Value = http
                .get(format!("{}/images/models/{id}/endpoints", api()))
                .timeout(Duration::from_secs(10))
                .send()
                .await
                .ok()?
                .error_for_status()
                .ok()?
                .json()
                .await
                .ok()?;
            Some((i, price_from_endpoints(&id, &body)?))
        });
    }
    while let Some(done) = tasks.join_next().await {
        if let Ok(Some((i, price))) = done {
            list[i].price = Some(price);
        }
    }
}

static MODELS: Mutex<Option<(Instant, Vec<ImageModel>)>> = Mutex::new(None);

/// Read a key file: the key is its first non-empty line.
fn read_key_file(path: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "file not found".to_string(),
        std::io::ErrorKind::PermissionDenied => "can't read the file (permission denied)".to_string(),
        _ => format!("can't read the file: {e}"),
    })?;
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "the file is empty".to_string())
}

/// The API key and where it came from: the key file named in the config, or
/// the OPENROUTER_API_KEY environment variable.
fn api_key(config: &Config) -> Option<(String, &'static str)> {
    if let Some(path) = &config.generate.openrouter_key_file {
        if let Ok(k) = read_key_file(path) {
            return Some((k, "file"));
        }
    }
    std::env::var(ENV_KEY).ok().filter(|k| !k.trim().is_empty()).map(|k| (k.trim().to_string(), "env"))
}

pub fn upstream(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, msg.into())
}

/// The API key, or an error saying what to do about it.
pub fn require_key(config: &Config) -> OpResult<String> {
    api_key(config).map(|(k, _)| k).ok_or_else(|| {
        let msg = match &config.generate.openrouter_key_file {
            Some(path) => match read_key_file(path) {
                Err(e) => format!("can't read the OpenRouter key file {}: {e}", display_path(path)),
                Ok(_) => "add your OpenRouter API key first".into(),
            },
            None => "add your OpenRouter API key first".into(),
        };
        ApiError(StatusCode::PRECONDITION_REQUIRED, msg)
    })
}

/// Image models, newest first. Cached for a while.
pub async fn models(s: &AppState) -> OpResult<Vec<ImageModel>> {
    if let Some((at, list)) = MODELS.lock().unwrap().as_ref() {
        if at.elapsed() < MODELS_TTL {
            return Ok(list.clone());
        }
    }
    let fail = |e: reqwest::Error| upstream(format!("couldn't load the model list from OpenRouter: {e}"));
    let body: Value = s
        .http
        .get(format!("{}/images/models", api()))
        .send()
        .await
        .map_err(fail)?
        .error_for_status()
        .map_err(fail)?
        .json()
        .await
        .map_err(fail)?;
    let mut list: Vec<ImageModel> = body["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| {
            // Only models that take a text prompt (not e.g. background removers).
            m["architecture"]["input_modalities"].as_array().is_none_or(|a| a.iter().any(|v| v == "text"))
        })
        .filter_map(|m| {
            Some(ImageModel {
                id: m["id"].as_str()?.to_string(),
                name: m["name"].as_str().unwrap_or_default().to_string(),
                description: m["description"].as_str().unwrap_or_default().to_string(),
                aspect_ratios: m["supported_parameters"]["aspect_ratio"]["values"]
                    .as_array()
                    .map(|v| v.iter().filter_map(|r| r.as_str().map(str::to_string)).collect())
                    .unwrap_or_default(),
                created: m["created"].as_u64().unwrap_or(0),
                price: None,
                max_references: m["supported_parameters"]["input_references"]["max"].as_u64().unwrap_or(0) as u32,
                min_references: m["supported_parameters"]["input_references"]["min"].as_u64().unwrap_or(0) as u32,
            })
        })
        .collect();
    list.sort_by(|a, b| b.created.cmp(&a.created));
    fill_prices(s, &mut list).await;
    *MODELS.lock().unwrap() = Some((Instant::now(), list.clone()));
    Ok(list)
}

fn default_model(list: &[ImageModel]) -> Option<String> {
    DEFAULT_MODELS
        .iter()
        .find(|id| list.iter().any(|m| &m.id == *id))
        .map(|id| id.to_string())
        .or_else(|| list.first().map(|m| m.id.clone()))
}

/// Generate an image from a prompt and add it to the open board.
pub async fn generate(
    s: &AppState,
    prompt: &str,
    model: Option<&str>,
    aspect: Option<&str>,
    refs: &[RefInput],
    place: Place,
) -> OpResult {
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return Err(bad("describe the image to generate"));
    }
    if refs.len() > MAX_REFS {
        return Err(bad(format!("at most {MAX_REFS} reference images can be sent")));
    }
    let (key, saved_model, root) = {
        let app = s.app.lock().await;
        let b = app.board.as_ref().ok_or_else(ops::no_board)?;
        // (there's room for it, if it should go in a zone)
        let w = place.w.unwrap_or(Kind::Image.default_width());
        let shape = aspect.and_then(crate::video::ratio).unwrap_or(1.0);
        b.reserve(&place, w, w / shape).map_err(|e| bad(e.to_string()))?;
        (require_key(&app.config)?, app.config.generate.model.clone(), b.root.clone())
    };

    let list = models(s).await.unwrap_or_default();
    let model = match model.map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => m.to_string(),
        None => saved_model
            .filter(|m| list.is_empty() || list.iter().any(|x| &x.id == m))
            .or_else(|| default_model(&list))
            .ok_or_else(|| bad("choose a model"))?,
    };
    let aspect = aspect.map(str::trim).filter(|a| !a.is_empty() && *a != "auto");
    // Only send an aspect ratio the model takes; others would be rejected.
    let send_aspect = aspect.filter(|a| match list.iter().find(|m| m.id == model) {
        Some(m) => m.aspect_ratios.iter().any(|r| r == a),
        None => true,
    });

    // Check the model takes this many references before preparing them.
    if let Some(m) = list.iter().find(|m| m.id == model) {
        let name = m.name.split_once(": ").map_or(m.name.as_str(), |(_, n)| n);
        let n = refs.len() as u32;
        if n > 0 && m.max_references == 0 {
            return Err(bad(format!("{name} doesn't take reference images — choose a model that does, or remove them")));
        }
        if n > m.max_references && m.max_references > 0 {
            return Err(bad(format!("{name} takes at most {} reference image{}", m.max_references, if m.max_references == 1 { "" } else { "s" })));
        }
        if n < m.min_references {
            return Err(bad(format!("{name} edits an existing image — attach at least {} reference image{}", m.min_references, if m.min_references == 1 { "" } else { "s" })));
        }
    }
    let sent_prompt = name_images(prompt, refs.len(), |n| format!("Image {n}"))?;
    let prepared = prepare_refs(s, &root, refs).await?;
    let (references, data_urls): (Vec<GenRef>, Vec<String>) = prepared.into_iter().unzip();

    let started = crate::board::now();
    let clock = Instant::now();
    let result = request_image(s, &key, &model, &sent_prompt, send_aspect, &data_urls).await;
    let mut record = Generation {
        id: crate::board::new_id(),
        media: Media::Image,
        status: GenerationStatus::Ok,
        prompt: prompt.to_string(),
        model: model.clone(),
        model_name: list.iter().find(|m| m.id == model).map(|m| m.name.clone()),
        aspect_ratio: send_aspect.map(str::to_string),
        resolution: None,
        seconds: None,
        audio: None,
        started,
        duration_ms: clock.elapsed().as_millis() as u64,
        cost: None,
        provider: None,
        openrouter_id: None,
        width: None,
        height: None,
        item: None,
        error: None,
        references,
        job: None,
    };

    let mut app = s.app.lock().await;
    app.config.generate.model = Some(model.clone());
    if let Some(a) = aspect {
        app.config.generate.aspect_ratio = Some(a.to_string());
    }
    app.config.save();

    // The image (or the failure) goes to the board it was asked for, even if
    // another board was opened meanwhile.
    let mut other;
    let b: &mut Board = match app.board.as_mut().filter(|b| b.root == root) {
        Some(b) => b,
        None => {
            other = Board::open(&root)?;
            &mut other
        }
    };
    let image = match result {
        Ok(image) => image,
        Err(e) => {
            record.status = GenerationStatus::Failed;
            record.cost = e.cost;
            record.provider = e.provider;
            record.openrouter_id = e.openrouter_id;
            record.error = Some(e.error.1.clone());
            b.log_generation(record)?;
            return Err(e.error);
        }
    };
    record.cost = image.cost;
    record.provider = image.provider;
    record.openrouter_id = image.openrouter_id;

    // File name from the first few words of the prompt.
    let name: String = prompt.split_whitespace().take(6).collect::<Vec<_>>().join("-").to_lowercase();
    let w = place.w.unwrap_or(Kind::Image.default_width()).max(20.0);
    let h = imagesize::blob_size(&image.bytes).map_or(w, |s| w * s.height as f64 / s.width.max(1) as f64);
    let place = b.settle_anyway(place, w, h);   // (it's paid for: never fail now)
    let mut item = b.add_media(&image.bytes, &name, place, None)?;
    record.width = item.iw;
    record.height = item.ih;
    record.item = Some(item.id.clone());
    item.generation = Some(record.clone());
    if let Some(it) = b.index.items.iter_mut().find(|i| i.id == item.id) {
        *it = item.clone();
    }
    b.log_generation(record)?;
    Ok(ops::item_view(s, b, &item))
}

/// Most reference images one generation can be given (OpenRouter's limit).
const MAX_REFS: usize = 16;
/// References are sent no larger than this on their longer side.
const REF_MAX_EDGE: u32 = 2048;
/// Where copies of reference images are kept, inside the board folder.
const REFS_DIR: &str = ".refs";

/// An image for a generation to work from. It has to be on the board: add it
/// there first.
#[derive(Deserialize, ToSchema, Clone, Debug)]
pub struct RefInput {
    /// An image item on the open board (any page), by id.
    pub item: String,
}

/// Prompts can point at a reference as `@Image1`, `@Image2`…: put it the way
/// the model expects (`name`, given the number). It has to be one of `count`.
pub fn name_images(prompt: &str, count: usize, name: impl Fn(usize) -> String) -> OpResult<String> {
    const TAG: &str = "@image";
    let mut out = String::new();
    let mut rest = prompt;
    while let Some(at) = rest.find('@') {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let digits = match tail.get(..TAG.len()) {
            Some(t) if t.eq_ignore_ascii_case(TAG) => tail[TAG.len()..].bytes().take_while(u8::is_ascii_digit).count(),
            _ => 0,
        };
        if digits == 0 {
            out.push('@');
            rest = &tail[1..];
            continue;
        }
        let end = TAG.len() + digits;
        match tail[TAG.len()..end].parse::<usize>() {
            Ok(n) if (1..=count).contains(&n) => out.push_str(&name(n)),
            _ => return Err(bad(format!("the prompt mentions {}, but {}", &tail[..end], match count {
                0 => "there are no reference images".to_string(),
                1 => "there's only 1 reference image".to_string(),
                n => format!("there are only {n} reference images"),
            }))),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Turn the references into images the model can take: each is copied
/// (shrunk if large) into the board's `.refs` folder and encoded as a data URL.
pub async fn prepare_refs(s: &AppState, root: &Path, refs: &[RefInput]) -> OpResult<Vec<(GenRef, String)>> {
    let mut out = vec![];
    for (n, r) in refs.iter().enumerate() {
        let which = || format!("reference {}", n + 1);
        let id = &r.item;
        let path = {
            let app = s.app.lock().await;
            let b = app.board.as_ref().ok_or_else(ops::no_board)?;
            let it = b.index.items.iter().find(|i| &i.id == id)
                .ok_or_else(|| bad(format!("{}: there's no item {id} on this board", which())))?;
            if it.kind != Kind::Image {
                return Err(bad(format!("{}: item {id} isn't an image", which())));
            }
            b.resolve(&it.file).ok_or_else(|| bad(format!("{}: the image file of item {id} is missing", which())))?
        };
        let bytes = tokio::fs::read(&path).await?;
        let ext = match crate::board::sniff_image(&bytes) {
            Some("svg") => return Err(bad(format!("{}: SVG images can't be used as references", which()))),
            Some(e) => e,
            None => return Err(bad(format!("{}: that isn't an image", which()))),
        };
        // Large pictures are shrunk: models don't need more, and it keeps the request small.
        let (bytes, ext) = tokio::task::spawn_blocking(move || match crate::thumbs::shrink_bytes(&bytes, REF_MAX_EDGE) {
            Some((small, e)) => (small, e),
            None => (bytes, ext),
        })
        .await
        .map_err(|e| bad(format!("couldn't prepare the reference: {e}")))?;
        let name = format!("{:016x}.{ext}", crate::thumbs::hash_bytes(&bytes));
        let dir = root.join(REFS_DIR);
        let dest = dir.join(&name);
        if !dest.is_file() {
            tokio::fs::create_dir_all(&dir).await?;
            tokio::fs::write(&dest, &bytes).await?;
        }
        let origin = GenRef { file: format!("{REFS_DIR}/{name}"), item: Some(id.clone()), url: None, role: None };
        let mime = crate::board::mime_for(&dest);
        out.push((origin, format!("data:{mime};base64,{}", B64.encode(&bytes))));
    }
    Ok(out)
}

struct Image {
    bytes: Vec<u8>,
    cost: Option<f64>,
    provider: Option<String>,
    openrouter_id: Option<String>,
}

struct Failure {
    error: ApiError,
    cost: Option<f64>,
    provider: Option<String>,
    openrouter_id: Option<String>,
}

impl From<ApiError> for Failure {
    fn from(error: ApiError) -> Self {
        Failure { error, cost: None, provider: None, openrouter_id: None }
    }
}

/// Ask OpenRouter for one image.
async fn request_image(
    s: &AppState,
    key: &str,
    model: &str,
    prompt: &str,
    aspect: Option<&str>,
    references: &[String],
) -> Result<Image, Failure> {
    let mut req = json!({ "model": model, "prompt": prompt });
    if let Some(a) = aspect {
        req["aspect_ratio"] = json!(a);
    }
    if !references.is_empty() {
        req["input_references"] = json!(references.iter()
            .map(|u| json!({ "type": "image_url", "image_url": { "url": u } }))
            .collect::<Vec<_>>());
    }
    let resp = s
        .http
        .post(format!("{}/images", api()))
        .bearer_auth(key)
        .header("X-Title", "Moodboard")
        .timeout(GENERATE_TIMEOUT)
        .json(&req)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                upstream("the model took too long to respond")
            } else {
                upstream(format!("couldn't reach OpenRouter: {e}"))
            }
        })?;
    let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
    let provider = header("x-provider-name");
    let openrouter_id = header("x-generation-id");
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    let cost = body["usage"]["cost"].as_f64();
    let fail = |error: ApiError| Failure { error, cost, provider: provider.clone(), openrouter_id: openrouter_id.clone() };
    if !status.is_success() {
        let msg = body["error"]["message"].as_str().unwrap_or("").trim().to_string();
        return Err(fail(upstream(match status.as_u16() {
            401 => "OpenRouter didn't accept the API key — check it in the generate settings".to_string(),
            402 => "your OpenRouter account is out of credits".to_string(),
            429 => "OpenRouter is busy — try again in a moment".to_string(),
            _ if !msg.is_empty() => msg,
            code => format!("OpenRouter returned an error ({code})"),
        })));
    }
    let out = &body["data"][0];
    let bytes = if let Some(b64) = out["b64_json"].as_str() {
        B64.decode(b64).map_err(|_| fail(upstream("OpenRouter sent an image that couldn't be read")))?
    } else if let Some(url) = out["url"].as_str() {
        let dl = |e: reqwest::Error| fail(upstream(format!("couldn't download the generated image: {e}")));
        s.http.get(url).send().await.map_err(dl)?.error_for_status().map_err(dl)?.bytes().await.map_err(dl)?.to_vec()
    } else {
        return Err(fail(upstream("the model didn't return an image — try rephrasing the prompt")));
    };
    if crate::board::sniff_image(&bytes).is_none() {
        return Err(fail(upstream("the model returned something that isn't an image")));
    }
    Ok(Image { bytes, cost, provider, openrouter_id })
}

// ---------- REST ----------

type ApiResult<T = Json<Value>> = Result<T, ApiError>;

fn settings_view(config: &Config) -> Value {
    let key = api_key(config);
    let file = config.generate.openrouter_key_file.as_ref();
    json!({
        "openrouter": {
            "connected": key.is_some(),
            // Enough to recognise the key, without showing it.
            "hint": key.as_ref().map(|(k, _)| {
                let tail: String = k.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                format!("…{tail}")
            }),
            "from_env": key.as_ref().is_some_and(|(_, from)| *from == "env"),
            // The key file, and whether the app made it (from a pasted key).
            "file": file.map(|p| display_path(p)),
            "file_managed": file.is_some() && file == Config::default_key_file().as_ref(),
            "file_error": file.and_then(|p| read_key_file(p).err()),
        },
        "model": config.generate.model,
        "aspect_ratio": config.generate.aspect_ratio,
        "video": config.generate.video,
    })
}

/// Image generation settings, for the UI.
pub async fn get_settings(State(s): State<Shared>) -> ApiResult {
    Ok(Json(settings_view(&s.app.lock().await.config)))
}

#[derive(Deserialize)]
pub struct KeyBody {
    /// A pasted key: saved to the app's own key file.
    key: Option<String>,
    /// Or a file that already holds the key: the config just points to it.
    file: Option<String>,
}

/// Set the OpenRouter API key, after checking it with OpenRouter.
pub async fn set_key(State(s): State<Shared>, Json(b): Json<KeyBody>) -> ApiResult {
    let file = b.file.as_deref().map(str::trim).filter(|f| !f.is_empty()).map(ops::expand_path);
    let key = match &file {
        Some(path) => read_key_file(path).map_err(|e| bad(format!("{}: {e}", display_path(path))))?,
        None => b.key.as_deref().unwrap_or("").trim().to_string(),
    };
    if key.is_empty() {
        return Err(bad("paste your OpenRouter API key"));
    }
    store_key(&s, &key, file).await?;
    Ok(Json(settings_view(&s.app.lock().await.config)))
}

/// Use this key from now on (one the app was given by signing in).
pub async fn save_key(s: &AppState, key: &str) -> OpResult<()> {
    store_key(s, key, None).await
}

/// Check a key with OpenRouter, then keep it in the app's own key file, or
/// remember the user's `file` that holds it.
async fn store_key(s: &AppState, key: &str, file: Option<std::path::PathBuf>) -> OpResult<()> {
    let resp = s
        .http
        .get(format!("{}/key", api()))
        .bearer_auth(key)
        .send()
        .await
        .map_err(|e| upstream(format!("couldn't reach OpenRouter: {e}")))?;
    match resp.status().as_u16() {
        200..=299 => {}
        401 | 403 => return Err(bad("OpenRouter didn't accept that key")),
        code => return Err(upstream(format!("couldn't check the key with OpenRouter ({code})"))),
    }
    let mut app = s.app.lock().await;
    let path = match file {
        Some(path) => path,
        None => {
            let path = Config::default_key_file().ok_or_else(|| bad("no settings folder on this system"))?;
            write_private(&path, key)?;
            path
        }
    };
    let old = app.config.generate.openrouter_key_file.replace(path.clone());
    // Switching to the user's own file: drop the copy the app had made.
    if old.is_some() && old != Some(path) && old == Config::default_key_file() {
        let _ = std::fs::remove_file(old.unwrap());
    }
    app.config.save();
    crate::search::poke();
    Ok(())
}

/// Forget the OpenRouter API key. A key file the app made is deleted; the
/// user's own key file is left alone.
pub async fn remove_key(State(s): State<Shared>) -> ApiResult {
    let mut app = s.app.lock().await;
    if let Some(path) = app.config.generate.openrouter_key_file.take() {
        if Some(&path) == Config::default_key_file().as_ref() {
            let _ = std::fs::remove_file(&path);
        }
    }
    app.config.save();
    Ok(Json(settings_view(&app.config)))
}

/// List image models
///
/// Image generation models available on OpenRouter, newest first.
#[utoipa::path(get, path = "/api/images/models", tag = "generate",
    responses(
        (status = 200, description = "Image models, newest first", body = Vec<ImageModel>),
        (status = 502, description = "OpenRouter couldn't be reached", body = ErrorOut),
    ))]
pub async fn list_models(State(s): State<Shared>) -> ApiResult<Json<Vec<ImageModel>>> {
    Ok(Json(models(&s).await?))
}

#[derive(Deserialize, ToSchema)]
pub struct GenerateBody {
    /// What to generate.
    prompt: String,
    /// OpenRouter model id (see `/api/images/models`). Defaults to the model used last.
    model: Option<String>,
    /// Aspect ratio such as `1:1`, `4:3`, `3:4`, `16:9` or `9:16`. Ignored if the model doesn't support it.
    aspect_ratio: Option<String>,
    /// Reference images for the model to work from (edit, restyle, combine…),
    /// in order. Only for models whose `max_references` is above 0.
    /// The prompt can point at them as `@Image1`, `@Image2`…
    #[serde(default)]
    references: Vec<RefInput>,
    #[serde(flatten)]
    place: Place,
}

/// Generate an image
///
/// Generates an image with OpenRouter and adds it to the open board. Needs an
/// OpenRouter API key, set in the app. Can take up to a few minutes, and is
/// billed to the OpenRouter account.
#[utoipa::path(post, path = "/api/images/generate", tag = "generate", request_body = GenerateBody,
    responses(
        (status = 200, description = "The new item", body = ItemOut),
        (status = 400, description = "Empty prompt", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 428, description = "No OpenRouter API key is set", body = ErrorOut),
        (status = 502, description = "OpenRouter or the model failed", body = ErrorOut),
    ))]
pub async fn generate_image(State(s): State<Shared>, Json(b): Json<GenerateBody>) -> ApiResult {
    Ok(Json(generate(&s, &b.prompt, b.model.as_deref(), b.aspect_ratio.as_deref(), &b.references, b.place).await?))
}
