//! Image models and generating an image with OpenRouter's Images API.
//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/image-generation

use super::Client;
use crate::error::Error;
use crate::media::sniff::sniff_image;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::Serialize;
use serde_json::{Value, json};
use std::time::Duration;
use utoipa::ToSchema;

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
    let entries: Vec<&Value> = body["endpoints"].as_array()?.iter()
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

fn read_model(m: &Value) -> Option<ImageModel> {
    let refs = &m["supported_parameters"]["input_references"];
    Some(ImageModel {
        id: m["id"].as_str()?.to_string(),
        name: m["name"].as_str().unwrap_or_default().to_string(),
        description: m["description"].as_str().unwrap_or_default().to_string(),
        aspect_ratios: m["supported_parameters"]["aspect_ratio"]["values"].as_array()
            .map(|v| v.iter().filter_map(|r| r.as_str().map(str::to_string)).collect())
            .unwrap_or_default(),
        created: m["created"].as_u64().unwrap_or(0),
        price: None,
        max_references: refs["max"].as_u64().unwrap_or(0) as u32,
        min_references: refs["min"].as_u64().unwrap_or(0) as u32,
    })
}

/// What an image generation came back with: the image, or why not; and what's
/// known of the request either way.
pub struct Answer {
    pub image: Result<Vec<u8>, Error>,
    pub cost: Option<f64>,
    pub provider: Option<String>,
    pub openrouter_id: Option<String>,
}

impl Client {
    /// Image models that take a text prompt, newest first, with their prices.
    pub async fn image_models(&self) -> Result<Vec<ImageModel>, Error> {
        let fail = |e: reqwest::Error| Error::upstream(format!("couldn't load the model list from OpenRouter: {e}"));
        let body: Value = self.http.get(self.url("/images/models")).send().await.map_err(fail)?
            .error_for_status().map_err(fail)?.json().await.map_err(fail)?;
        let mut list: Vec<ImageModel> = body["data"].as_array().into_iter().flatten()
            // (only models that take a text prompt, not e.g. background removers)
            .filter(|m| m["architecture"]["input_modalities"].as_array().is_none_or(|a| a.iter().any(|v| v == "text")))
            .filter_map(read_model)
            .collect();
        list.sort_by_key(|m| std::cmp::Reverse(m.created));
        self.fill_prices(&mut list).await;
        Ok(list)
    }

    /// Look up prices for all models at once (each model's endpoints are a separate request).
    async fn fill_prices(&self, list: &mut [ImageModel]) {
        let limit = std::sync::Arc::new(tokio::sync::Semaphore::new(12));
        let mut tasks = tokio::task::JoinSet::new();
        for (i, m) in list.iter().enumerate() {
            let (http, url, id, limit) = (self.http.clone(), self.url(&format!("/images/models/{}/endpoints", m.id)), m.id.clone(), limit.clone());
            tasks.spawn(async move {
                let _permit = limit.acquire().await.ok()?;
                let body: Value = http.get(url).timeout(Duration::from_secs(10)).send().await.ok()?
                    .error_for_status().ok()?.json().await.ok()?;
                Some((i, price_from_endpoints(&id, &body)?))
            });
        }
        while let Some(done) = tasks.join_next().await {
            if let Ok(Some((i, price))) = done {
                list[i].price = Some(price);
            }
        }
    }

    /// Ask for one image. `references`: data URLs of images to work from.
    pub async fn generate_image(&self, key: &str, model: &str, prompt: &str, aspect: Option<&str>, references: &[String]) -> Answer {
        let mut req = json!({ "model": model, "prompt": prompt });
        if let Some(a) = aspect {
            req["aspect_ratio"] = json!(a);
        }
        if !references.is_empty() {
            req["input_references"] = json!(references.iter()
                .map(|u| json!({ "type": "image_url", "image_url": { "url": u } }))
                .collect::<Vec<_>>());
        }
        let failed = |e: Error| Answer { image: Err(e), cost: None, provider: None, openrouter_id: None };
        let resp = match self.http.post(self.url("/images")).bearer_auth(key).header("X-Title", "Moodboard")
            .timeout(GENERATE_TIMEOUT).json(&req).send().await
        {
            Ok(r) => r,
            Err(e) if e.is_timeout() => return failed(Error::upstream("the model took too long to respond")),
            Err(e) => return failed(super::unreachable(e)),
        };
        let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let (provider, openrouter_id) = (header("x-provider-name"), header("x-generation-id"));
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        let image = if status.is_success() { self.image_in(&body).await } else { Err(refused(status.as_u16(), &body)) };
        Answer { image, cost: body["usage"]["cost"].as_f64(), provider, openrouter_id }
    }

    /// The image in a successful answer: in it, or at a link.
    async fn image_in(&self, body: &Value) -> Result<Vec<u8>, Error> {
        let out = &body["data"][0];
        let bytes = if let Some(b64) = out["b64_json"].as_str() {
            B64.decode(b64).map_err(|_| Error::upstream("OpenRouter sent an image that couldn't be read"))?
        } else if let Some(url) = out["url"].as_str() {
            let dl = |e: reqwest::Error| Error::upstream(format!("couldn't download the generated image: {e}"));
            self.http.get(url).send().await.map_err(dl)?.error_for_status().map_err(dl)?.bytes().await.map_err(dl)?.to_vec()
        } else {
            return Err(Error::upstream("the model didn't return an image — try rephrasing the prompt"));
        };
        if sniff_image(&bytes).is_none() {
            return Err(Error::upstream("the model returned something that isn't an image"));
        }
        Ok(bytes)
    }
}

/// Why OpenRouter said no, for the user.
pub(super) fn refused(code: u16, body: &Value) -> Error {
    let msg = body["error"]["message"].as_str().unwrap_or("").trim().to_string();
    Error::upstream(match code {
        401 => "OpenRouter didn't accept the API key — check it in the generate settings".to_string(),
        402 => "your OpenRouter account is out of credits".to_string(),
        429 => "OpenRouter is busy — try again in a moment".to_string(),
        _ if !msg.is_empty() => msg,
        code => format!("OpenRouter returned an error ({code})"),
    })
}
