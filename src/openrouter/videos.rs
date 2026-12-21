//! Video models and making a video with OpenRouter's Videos API.
//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/video-generation
//!
//! Video models differ a lot in what they take and how they're billed, so only
//! the ones listed in `PROFILES` are offered. Their limits (lengths, shapes,
//! resolutions, frames) and prices come from OpenRouter's model list; what the
//! list doesn't say in a uniform way (how to read the prices) is in the profile.

use super::{Client, unreachable};
use crate::error::Error;
use crate::media::sniff::sniff_video;
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;
use utoipa::ToSchema;

// ---------- the models offered ----------

/// How a model's `pricing_skus` are to be read.
enum Billing {
    /// Per second, with or without sound: `duration_seconds_with_audio[_720p]`.
    SecondsByAudio,
    /// Per second: `<prefix>[_720p]`.
    Seconds(&'static str),
    /// Per output token: width x height x 24 fps x seconds / 1024 tokens.
    Tokens,
}

struct Profile {
    id: &'static str,
    billing: Billing,
    references: References,
}

/// Reference images: pictures that guide the video without being a frame of
/// it. OpenRouter's catalog doesn't say who takes them or how many, so this
/// comes from each model's own documentation.
struct References {
    max: u32,
    /// How a prompt points at image number n (counted from 1).
    name: fn(usize) -> String,
    /// The only length that works with references, if there's just one.
    seconds: Option<u32>,
    /// The highest resolution that works with references, if it's not the model's own.
    resolution: Option<&'static str>,
}

const fn up_to(max: u32) -> References {
    References { max, name: |n| format!("Image {n}"), seconds: None, resolution: None }
}

/// To offer another model, add it here (it has to be in OpenRouter's video
/// model list, and make videos from text and first/last frames).
const PROFILES: &[Profile] = &[
    Profile { id: "google/veo-3.1-fast", billing: Billing::SecondsByAudio, references: References { seconds: Some(8), ..up_to(3) } },
    Profile { id: "google/veo-3.1", billing: Billing::SecondsByAudio, references: References { seconds: Some(8), ..up_to(3) } },
    Profile { id: "google/veo-3.1-lite", billing: Billing::SecondsByAudio, references: up_to(0) },
    // (Seedance 2.6 takes 30, but that's more than is any use here)
    Profile { id: "bytedance/seedance-2.6", billing: Billing::Tokens, references: up_to(16) },
    Profile { id: "bytedance/seedance-2.5-flash", billing: Billing::Tokens, references: up_to(10) },
    Profile { id: "alibaba/wan-3.0", billing: Billing::Seconds("duration_seconds"), references: up_to(10) },
    Profile { id: "minimax/hailuo-3", billing: Billing::Seconds("duration_seconds"), references: up_to(9) },
    Profile {
        id: "x-ai/grok-imagine-video-1.5",
        billing: Billing::Seconds("cents_per_video_output_second"),
        references: References { name: |n| format!("<IMAGE_{}>", n - 1), resolution: Some("720p"), ..up_to(14) },
    },
    Profile { id: "runway/gen-4.5", billing: Billing::Seconds("cents_per_second_output"), references: up_to(0) },
    // (made at its default quality, "high")
    Profile { id: "black-forest-labs/flux-3-1-video", billing: Billing::Seconds("cents_per_second_output_high"), references: up_to(8) },
];

pub const DEFAULT_SECONDS: u32 = 5;
pub const DEFAULT_RESOLUTION: &str = "720p";

/// Whether a model's videos have sound.
#[derive(Serialize, Clone, Copy, PartialEq, Debug, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum Audio {
    /// Can be turned on or off.
    Optional,
    Always,
    Never,
}

/// A video model that can be used, with its limits.
#[derive(Serialize, Clone, ToSchema)]
pub struct VideoModel {
    /// Model id, e.g. `google/veo-3.1-fast`.
    pub id: String,
    /// Display name, e.g. "Google: Veo 3.1 Fast".
    pub name: String,
    pub description: String,
    /// When the model was added to OpenRouter (Unix seconds).
    pub created: u64,
    pub aspect_ratios: Vec<String>,
    /// Resolutions, smallest first.
    pub resolutions: Vec<String>,
    /// Lengths it can make, in seconds.
    pub durations: Vec<u32>,
    pub audio: Audio,
    /// Can start from a given image.
    pub first_frame: bool,
    /// Can also end on a given image.
    pub last_frame: bool,
    /// What a second of video costs in US dollars, per resolution (when known).
    pub prices: Vec<VideoPrice>,
    /// US dollars for each first/last frame given, on top.
    pub per_frame: f64,
    /// How many reference images it takes: pictures that guide the video
    /// (characters, objects, style) without being a frame of it. 0 = none.
    pub max_references: u32,
    /// With references, videos can only be this long (in seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference_seconds: Option<u32>,
    /// The resolutions it can make with references.
    pub reference_resolutions: Vec<String>,
    /// US dollars for each reference image, on top.
    pub per_reference: f64,
}

#[derive(Serialize, Clone, ToSchema)]
pub struct VideoPrice {
    pub resolution: String,
    /// Price per second (with sound, if the model makes any), in US dollars.
    pub per_second: f64,
    /// Price per second without sound, if that's different.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_second_silent: Option<f64>,
    /// Price per second when reference images are given, if that's different.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_second_references: Option<f64>,
}

/// Roughly how many pixels a frame has at a resolution.
fn pixels(resolution: &str) -> f64 {
    match resolution {
        "360p" => 640.0 * 360.0,
        "480p" => 854.0 * 480.0,
        "720p" => 1280.0 * 720.0,
        "768p" => 1366.0 * 768.0,
        "1080p" => 1920.0 * 1080.0,
        "2K" => 2560.0 * 1440.0,
        "4K" => 3840.0 * 2160.0,
        _ => 0.0,
    }
}

/// A price in US dollars: the one for this resolution, or else the general one.
fn sku(skus: &Value, key: &str, resolution: &str) -> Option<f64> {
    let get = |k: &str| skus[k].as_str().and_then(|v| v.parse::<f64>().ok()).or_else(|| skus[k].as_f64());
    let v = get(&format!("{key}_{}", resolution.to_lowercase())).or_else(|| get(key))?;
    Some(if key.contains("cents") { v / 100.0 } else { v })
}

/// US dollars per second of video: with sound, and without if that differs.
fn price(billing: &Billing, skus: &Value, resolution: &str) -> Option<(f64, Option<f64>)> {
    let look = |key: &str| sku(skus, key, resolution);
    match billing {
        Billing::SecondsByAudio => {
            let on = look("duration_seconds_with_audio")?;
            Some((on, look("duration_seconds_without_audio").filter(|off| *off != on)))
        }
        Billing::Seconds(prefix) => Some((look(prefix)?, None)),
        Billing::Tokens => Some((look("video_tokens")? * pixels(resolution) * 24.0 / 1024.0, None)).filter(|p| p.0 > 0.0),
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

/// The models we offer, as OpenRouter describes them.
fn read_models(body: &Value) -> Vec<VideoModel> {
    let all = body["data"].as_array().map(Vec::as_slice).unwrap_or_default();
    PROFILES
        .iter()
        .filter_map(|p| {
            let m = all.iter().find(|m| m["id"] == p.id)?;
            let mut resolutions = strings(&m["supported_resolutions"]);
            resolutions.sort_by(|a, b| pixels(a).total_cmp(&pixels(b)));
            // (-1 means "you choose": left out, as the price would be anyone's guess)
            let mut durations: Vec<u32> = m["supported_durations"].as_array().into_iter().flatten()
                .filter_map(|d| d.as_u64()).map(|d| d as u32).collect();
            durations.sort();
            let toggle = m["output_modalities"].as_array().into_iter().flatten()
                .any(|o| !o["supported_parameters"]["generate_audio"].is_null());
            let frames = strings(&m["supported_frame_images"]);
            let skus = &m["pricing_skus"];
            let dollars = |key: &str| skus[key].as_str().and_then(|c| c.parse::<f64>().ok()).unwrap_or(0.0);
            Some(VideoModel {
                id: p.id.to_string(),
                name: m["name"].as_str().unwrap_or(p.id).to_string(),
                description: m["description"].as_str().unwrap_or_default().to_string(),
                created: m["created"].as_u64().unwrap_or(0),
                aspect_ratios: strings(&m["supported_aspect_ratios"]),
                audio: match (toggle, m["generate_audio"].as_bool()) {
                    (true, _) => Audio::Optional,
                    (false, Some(true)) => Audio::Always,
                    _ => Audio::Never,
                },
                first_frame: frames.iter().any(|f| f == "first_frame"),
                last_frame: frames.iter().any(|f| f == "last_frame"),
                prices: resolutions.iter().filter_map(|r| {
                    let (per_second, per_second_silent) = price(&p.billing, skus, r)?;
                    // (FLUX has a dearer rate for videos made with references)
                    let per_second_references = match p.billing {
                        Billing::Seconds(k) if k.contains("_output_") && p.references.max > 0 => {
                            sku(skus, &k.replace("_output_", "_reference_"), r).filter(|x| *x != per_second)
                        }
                        _ => None,
                    };
                    Some(VideoPrice { resolution: r.clone(), per_second, per_second_silent, per_second_references })
                }).collect(),
                per_frame: dollars("cents_per_image_input") / 100.0,
                max_references: p.references.max,
                reference_seconds: p.references.seconds,
                reference_resolutions: resolutions.iter()
                    .filter(|r| p.references.max > 0 && p.references.resolution.is_none_or(|top| pixels(r) <= pixels(top)))
                    .cloned().collect(),
                per_reference: dollars("cents_per_image_input") / 100.0 + dollars("reference_images"),
                resolutions,
                durations,
            })
        })
        .collect()
}

/// How a prompt to this model points at reference image n (counted from 1).
pub fn image_name(model: &str) -> fn(usize) -> String {
    PROFILES.iter().find(|p| p.id == model).map_or(up_to(0).name, |p| p.references.name)
}

/// How a job is going.
pub enum Check {
    Waiting(Option<u32>),
    Done(Vec<u8>, Option<f64>),
    Failed(String, Option<f64>),
    /// Couldn't find out: ask again later.
    Trouble(String, Option<f64>),
}

impl Client {
    /// The video models that can be used, the preferred one first.
    pub async fn video_models(&self) -> Result<Vec<VideoModel>, Error> {
        let fail = |e: reqwest::Error| Error::upstream(format!("couldn't load the video model list from OpenRouter: {e}"));
        let body: Value = self.http.get(self.url("/videos/models")).send().await.map_err(fail)?
            .error_for_status().map_err(fail)?.json().await.map_err(fail)?;
        let list = read_models(&body);
        if list.is_empty() {
            return Err(Error::upstream("OpenRouter offers none of the supported video models right now"));
        }
        Ok(list)
    }

    /// Hand a job to OpenRouter: returns its id and where to ask about it.
    pub async fn submit_video(&self, key: &str, req: &Value) -> Result<(String, String), Error> {
        // It may have started even though we didn't hear back, and trying again would pay twice.
        const UNSURE: &str = "the video may have been started anyway, so check openrouter.ai/activity before trying again";
        let resp = self.http.post(self.url("/videos")).bearer_auth(key).header("X-Title", "Moodboard")
            .timeout(Duration::from_secs(180)).json(req).send().await
            .map_err(|e| if e.is_connect() { unreachable(e) } else { Error::upstream(format!("OpenRouter didn't answer — {UNSURE}")) })?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = body["error"]["message"].as_str().unwrap_or("").trim();
            return Err(match status.as_u16() {
                402 if !msg.is_empty() => Error::upstream(format!("not enough OpenRouter credits for this video ({msg})")),
                402 => Error::upstream("not enough OpenRouter credits for this video"),
                500.. => Error::upstream(format!("OpenRouter had a problem{} — {UNSURE}", if msg.is_empty() { String::new() } else { format!(" ({msg})") })),
                code => super::images::refused(code, &body),
            });
        }
        let id = body["id"].as_str().ok_or_else(|| Error::upstream(format!("OpenRouter's answer made no sense — {UNSURE}")))?.to_string();
        let url = body["polling_url"].as_str().map(str::to_string).unwrap_or_else(|| self.url(&format!("/videos/{id}")));
        Ok((id, url))
    }

    /// Ask how job `id` is going (at `polling_url`, if that's really
    /// OpenRouter's), and fetch the video when it's done.
    pub async fn check_video(&self, key: &str, id: &str, polling_url: &str) -> Check {
        let trouble = |m: String| Check::Trouble(m, None);
        let poll = if self.trusted(polling_url) { polling_url.to_string() } else { self.url(&format!("/videos/{id}")) };
        let resp = match self.http.get(&poll).bearer_auth(key).send().await {
            Ok(r) => r,
            Err(e) => return trouble(format!("couldn't reach OpenRouter: {e}")),
        };
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Check::Failed("OpenRouter doesn't know this video any more".into(), None);
        }
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return trouble(format!("OpenRouter returned an error ({status})"));
        }
        let cost = body["usage"]["cost"].as_f64();
        match body["status"].as_str() {
            Some("completed") => {}
            Some(st @ ("failed" | "cancelled" | "expired")) => {
                let why = body["error"].as_str().or(body["error"]["message"].as_str()).map(str::trim).filter(|e| !e.is_empty());
                return Check::Failed(why.map_or_else(|| format!("the video {}", match st {
                    "cancelled" => "was cancelled",
                    "expired" => "took too long to make",
                    _ => "couldn't be made",
                }), str::to_string), cost);
            }
            Some(_) => return Check::Waiting(body["progress"].as_f64().map(|p| p.clamp(0.0, 100.0) as u32)),
            None => return trouble("OpenRouter's answer made no sense".into()),
        }
        let url = body["unsigned_urls"][0].as_str().filter(|u| self.trusted(u)).map(str::to_string)
            .unwrap_or_else(|| self.url(&format!("/videos/{id}/content?index=0")));
        self.download_video(key, &url, cost).await
    }

    async fn download_video(&self, key: &str, url: &str, cost: Option<f64>) -> Check {
        let trouble = |m: String| Check::Trouble(m, cost);
        let resp = match self.http.get(url).bearer_auth(key).timeout(Duration::from_secs(900)).send().await {
            Ok(r) => r,
            Err(e) => return trouble(format!("couldn't download the video: {e}")),
        };
        match resp.status() {
            reqwest::StatusCode::GONE => return Check::Failed("the finished video was deleted before it could be downloaded".into(), cost),
            st if !st.is_success() => return trouble(format!("couldn't download the video ({st})")),
            _ => {}
        }
        match resp.bytes().await {
            Ok(b) if sniff_video(&b).is_some() => Check::Done(b.to_vec(), cost),
            Ok(_) => Check::Failed("the model returned something that isn't a video".into(), cost),
            Err(e) => trouble(format!("couldn't download the video: {e}")),
        }
    }
}
