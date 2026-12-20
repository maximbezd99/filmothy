//! Generating videos with OpenRouter's Videos API.
//! Docs: https://openrouter.ai/docs/guides/overview/multimodal/video-generation
//!
//! Video models differ a lot in what they take and how they're billed, so only
//! the ones listed in `PROFILES` are offered. Their limits (lengths, shapes,
//! resolutions, frames) and prices come from OpenRouter's model list; what the
//! list doesn't say in a uniform way (how to read the prices) is in the profile.
//!
//! A video takes minutes and is paid for once it's started, so the job is kept
//! on the board (`Generation::job`) and followed by a task of its own: it
//! survives closed tabs, other boards being opened, and restarts of the app.

use crate::board::{self, Board, GenRef, Generation, GenerationStatus, Job, Media, Place, RefRole};
use crate::generate::{self, RefInput, api, upstream};
use crate::ops::{self, ApiError, AppState, ErrorOut, OpResult, Shared, bad};
use axum::{Json, extract::State, http::StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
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

const DEFAULT_SECONDS: u32 = 5;
const DEFAULT_RESOLUTION: &str = "720p";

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

static MODELS: Mutex<Option<(Instant, Vec<VideoModel>)>> = Mutex::new(None);

/// The video models that can be used, the preferred one first (cached for a while).
pub async fn models(s: &AppState) -> OpResult<Vec<VideoModel>> {
    if let Some((at, list)) = MODELS.lock().unwrap().as_ref() {
        if at.elapsed() < generate::MODELS_TTL {
            return Ok(list.clone());
        }
    }
    let fail = |e: reqwest::Error| upstream(format!("couldn't load the video model list from OpenRouter: {e}"));
    let body: Value = s.http.get(format!("{}/videos/models", api())).send().await.map_err(fail)?
        .error_for_status().map_err(fail)?
        .json().await.map_err(fail)?;
    let list = read_models(&body);
    if list.is_empty() {
        return Err(upstream("OpenRouter offers none of the supported video models right now"));
    }
    *MODELS.lock().unwrap() = Some((Instant::now(), list.clone()));
    Ok(list)
}

// ---------- starting a video ----------

#[derive(Deserialize, ToSchema, Default)]
pub struct VideoBody {
    /// What happens in the video.
    pub prompt: String,
    /// Model id, one of `/api/videos/models`. Defaults to the model used last.
    pub model: Option<String>,
    /// One of the model's `aspect_ratios`. Default: the closest to the first frame, or else 16:9.
    pub aspect_ratio: Option<String>,
    /// One of the model's `resolutions`. Default: 720p if it has that.
    pub resolution: Option<String>,
    /// Length in seconds, one of the model's `durations`. Default: 5, or the closest it has.
    pub duration: Option<u32>,
    /// With sound (default true). Only for models whose `audio` is `optional`.
    pub audio: Option<bool>,
    /// Image the video starts from. Only for models with `first_frame`.
    pub first_frame: Option<RefInput>,
    /// Image the video ends on. Only for models with `last_frame`, and together with `first_frame`.
    pub last_frame: Option<RefInput>,
    /// Images that guide the video (a character, an object, a style) without
    /// being a frame of it. Only for models whose `max_references` is above 0,
    /// and not together with `first_frame`/`last_frame`. The prompt can point
    /// at them as `@Image1`, `@Image2`…
    #[serde(default)]
    pub references: Vec<RefInput>,
    #[serde(flatten)]
    pub place: Place,
}

pub fn ratio(a: &str) -> Option<f64> {
    let (w, h) = a.split_once(':')?;
    let r = w.parse::<f64>().ok()? / h.parse::<f64>().ok()?;
    (r.is_finite() && r > 0.0).then_some(r)
}

/// What's asked of the model, checked against what it can do.
#[derive(Debug, PartialEq)]
struct Choice {
    aspect: Option<String>,
    resolution: Option<String>,
    seconds: Option<u32>,
    /// Only for models where it's a choice.
    audio: Option<bool>,
}

/// `shape` is the first frame's width / height.
fn choose(m: &VideoModel, b: &VideoBody, shape: Option<f64>) -> OpResult<Choice> {
    let name = m.name.split_once(": ").map_or(m.name.as_str(), |(_, n)| n);
    let given = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty() && *v != "auto").map(str::to_string);
    let pick = |what: &str, v: String, list: &[String]| match list.iter().find(|x| x.eq_ignore_ascii_case(&v)) {
        Some(x) => Ok(x.clone()),
        None => Err(bad(format!("{name} can't make {what} {v} — it takes {}", list.join(", ")))),
    };
    let aspect = match given(&b.aspect_ratio) {
        Some(a) => Some(pick("aspect ratio", a, &m.aspect_ratios)?),
        None => {
            let want = shape.unwrap_or(16.0 / 9.0).ln();
            let off = |a: &String| ratio(a).map_or(f64::MAX, |r| (r.ln() - want).abs());
            m.aspect_ratios.iter().min_by(|a, b| off(a).total_cmp(&off(b))).cloned()
        }
    };
    let with_refs = !b.references.is_empty() && m.max_references > 0;
    let sizes = if with_refs { &m.reference_resolutions } else { &m.resolutions };
    let resolution = match given(&b.resolution) {
        Some(r) => Some(pick(if with_refs { "videos with reference images at" } else { "resolution" }, r, sizes)?),
        None => sizes.iter().find(|r| *r == DEFAULT_RESOLUTION).or(sizes.first()).cloned(),
    };
    let only = m.reference_seconds.filter(|_| !b.references.is_empty());
    let seconds = match b.duration {
        Some(d) if only.is_some_and(|o| o != d) => {
            return Err(bad(format!("with reference images, {name} only makes {}-second videos", only.unwrap_or(d))));
        }
        None if only.is_some() => only,
        Some(d) if m.durations.contains(&d) => Some(d),
        Some(d) => {
            let list: Vec<String> = m.durations.iter().map(u32::to_string).collect();
            return Err(bad(format!("{name} can't make a {d}-second video — it takes {} seconds", list.join(", "))));
        }
        None => m.durations.iter().min_by_key(|d| d.abs_diff(DEFAULT_SECONDS)).copied(),
    };
    let audio = match (m.audio, b.audio) {
        (Audio::Optional, a) => Some(a.unwrap_or(true)),
        (Audio::Always, Some(false)) => return Err(bad(format!("{name} always makes videos with sound"))),
        (Audio::Never, Some(true)) => return Err(bad(format!("{name} makes videos without sound"))),
        _ => None,
    };
    let refs = b.references.len();
    if refs > 0 && (b.first_frame.is_some() || b.last_frame.is_some()) {
        return Err(bad("use either first/last frames or reference images — a video can't take both"));
    }
    if refs > 0 && m.max_references == 0 {
        return Err(bad(format!("{name} doesn't take reference images, only a first frame{}", if m.last_frame { " and a last one" } else { "" })));
    }
    if refs > m.max_references as usize {
        return Err(bad(format!("{name} takes at most {} reference images", m.max_references)));
    }
    if b.last_frame.is_some() && b.first_frame.is_none() {
        return Err(bad("a last frame needs a first frame too"));
    }
    if b.first_frame.is_some() && !m.first_frame {
        return Err(bad(format!("{name} can't start from an image{}", if m.max_references > 0 { ", it only takes reference images" } else { "" })));
    }
    if b.last_frame.is_some() && !m.last_frame {
        return Err(bad(format!("{name} can't end on a given image — it only takes a first frame")));
    }
    Ok(Choice { aspect, resolution, seconds, audio })
}

/// Start making a video. Returns its generation record as soon as OpenRouter
/// has accepted the job; the video lands on the board when it's done.
pub async fn start(s: &Shared, b: VideoBody) -> OpResult<Generation> {
    let prompt = b.prompt.trim().to_string();
    if prompt.is_empty() {
        return Err(bad("describe the video to generate"));
    }
    let (saved, root) = {
        let app = s.app.lock().await;
        let root = app.board.as_ref().ok_or_else(ops::no_board)?;
        // (the page exists, and the zone has room)
        let w = b.place.w.unwrap_or(board::Kind::Video.default_width());
        root.reserve(&b.place, w, w / b.aspect_ratio.as_deref().and_then(ratio).unwrap_or(16.0 / 9.0)).map_err(|e| bad(e.to_string()))?;
        (app.config.generate.video.model.clone(), root.root.clone())
    };
    let list = models(s).await?;
    let model = match b.model.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        Some(id) => list.iter().find(|m| m.id == id).ok_or_else(|| {
            let ids: Vec<&str> = list.iter().map(|m| m.id.as_str()).collect();
            bad(format!("{id} isn't one of the supported video models: {}", ids.join(", ")))
        })?,
        None => list.iter().find(|m| Some(&m.id) == saved.as_ref()).unwrap_or(&list[0]),
    };
    let key = generate::require_key(&s.app.lock().await.config)?;
    // Say what's wrong before preparing the images.
    choose(model, &b, None)?;
    let name = match PROFILES.iter().find(|p| p.id == model.id) {
        Some(p) => p.references.name,
        None => up_to(0).name,
    };
    let sent_prompt = generate::name_images(&prompt, b.references.len(), name)?;
    // What each image is for, in the order they're prepared.
    let images: Vec<(RefRole, RefInput)> = b.first_frame.iter().map(|r| (RefRole::FirstFrame, r))
        .chain(b.last_frame.iter().map(|r| (RefRole::LastFrame, r)))
        .chain(b.references.iter().map(|r| (RefRole::Reference, r)))
        .map(|(role, r)| (role, r.clone()))
        .collect();
    let (roles, inputs): (Vec<RefRole>, Vec<RefInput>) = images.into_iter().unzip();
    let mut prepared = generate::prepare_refs(s, &root, &inputs).await?;
    for ((r, _), role) in prepared.iter_mut().zip(&roles) {
        r.role = Some(*role);
    }
    let shape = prepared.iter().find(|(r, _)| r.role == Some(RefRole::FirstFrame)).and_then(|(r, _)| imagesize::size(root.join(&r.file)).ok())
        .map(|z| z.width as f64 / z.height.max(1) as f64);
    let c = choose(model, &b, shape)?;

    let mut req = json!({ "model": model.id, "prompt": sent_prompt });
    if let Some(a) = &c.aspect { req["aspect_ratio"] = json!(a); }
    if let Some(r) = &c.resolution { req["resolution"] = json!(r); }
    if let Some(d) = c.seconds { req["duration"] = json!(d); }
    if let Some(a) = c.audio { req["generate_audio"] = json!(a); }
    let (references, urls): (Vec<GenRef>, Vec<String>) = prepared.into_iter().unzip();
    for (u, role) in urls.iter().zip(&roles) {
        let mut entry = json!({ "type": "image_url", "image_url": { "url": u } });
        let list = if *role == RefRole::Reference { "input_references" } else {
            entry["frame_type"] = json!(role);
            "frame_images"
        };
        match req[list].as_array_mut() {
            Some(l) => l.push(entry),
            None => req[list] = json!([entry]),
        }
    }

    let mut record = Generation {
        id: board::new_id(),
        media: Media::Video,
        status: GenerationStatus::Running,
        prompt,
        model: model.id.clone(),
        model_name: Some(model.name.clone()),
        aspect_ratio: c.aspect.clone(),
        resolution: c.resolution.clone(),
        seconds: c.seconds,
        audio: c.audio,
        started: board::now(),
        duration_ms: 0,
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
    let sent = submit(s, &key, &req).await.map(|(id, polling_url)| {
        record.openrouter_id = Some(id);
        polling_url
    });

    let mut app = s.app.lock().await;
    let v = &mut app.config.generate.video;
    v.model = Some(record.model.clone());
    v.aspect_ratio = c.aspect.clone().or(v.aspect_ratio.take());
    v.resolution = c.resolution;
    v.duration = c.seconds;
    v.audio = c.audio.or(v.audio);
    app.config.save();

    let w = b.place.w.unwrap_or(board::Kind::Video.default_width()).max(20.0);
    let h = w / c.aspect.as_deref().and_then(ratio).or(shape).unwrap_or(16.0 / 9.0);
    let out = on_board(&mut app, &root, |b2| {
        match &sent {
            Ok(polling_url) => {
                // (the page may have been deleted meanwhile: the video is paid for, so put it on the first one)
                let (page, x, y) = b2.reserve(&b2.settle_anyway(b.place.clone(), w, h), w, h)
                    .or_else(|_| b2.reserve(&Place { page: None, zone: None, ..b.place.clone() }, w, h))?;
                let caption = b.place.caption.clone().unwrap_or_default();
                record.job = Some(Job { polling_url: polling_url.clone(), x, y, w, h, page, caption });
            }
            Err(e) => {
                record.status = GenerationStatus::Failed;
                record.error = Some(e.1.clone());
            }
        }
        b2.log_generation(record.clone())?;
        Ok(record.clone())
    })?;
    drop(app);
    sent?;
    follow(s, &root, &out);
    Ok(out)
}

/// Hand the job to OpenRouter: returns its id and where to ask about it.
async fn submit(s: &AppState, key: &str, req: &Value) -> OpResult<(String, String)> {
    // It may have started even though we didn't hear back, and trying again would pay twice.
    const UNSURE: &str = "the video may have been started anyway, so check openrouter.ai/activity before trying again";
    let resp = s.http.post(format!("{}/videos", api()))
        .bearer_auth(key)
        .header("X-Title", "Moodboard")
        .timeout(Duration::from_secs(180))
        .json(req)
        .send()
        .await
        .map_err(|e| if e.is_connect() {
            upstream(format!("couldn't reach OpenRouter: {e}"))
        } else {
            upstream(format!("OpenRouter didn't answer — {UNSURE}"))
        })?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = body["error"]["message"].as_str().unwrap_or("").trim();
        return Err(upstream(match status.as_u16() {
            401 => "OpenRouter didn't accept the API key — check it in the generate settings".to_string(),
            402 if !msg.is_empty() => format!("not enough OpenRouter credits for this video ({msg})"),
            402 => "not enough OpenRouter credits for this video".to_string(),
            429 => "OpenRouter is busy — try again in a moment".to_string(),
            500.. => format!("OpenRouter had a problem{} — {UNSURE}", if msg.is_empty() { String::new() } else { format!(" ({msg})") }),
            _ if !msg.is_empty() => msg.to_string(),
            code => format!("OpenRouter returned an error ({code})"),
        }));
    }
    let id = body["id"].as_str().ok_or_else(|| upstream(format!("OpenRouter's answer made no sense — {UNSURE}")))?.to_string();
    let url = body["polling_url"].as_str().map(str::to_string).unwrap_or_else(|| format!("{}/videos/{id}", api()));
    Ok((id, url))
}

// ---------- following it until it's done ----------

/// Jobs being followed, by generation id: the board they're for (kept up to
/// date when it's renamed) and how far they are, in percent, if known.
static FOLLOWED: LazyLock<Mutex<HashMap<String, (PathBuf, Option<u32>)>>> = LazyLock::new(Default::default);

pub fn progress(id: &str) -> Option<u32> {
    FOLLOWED.lock().unwrap().get(id)?.1
}

/// A board's folder was renamed.
pub fn board_moved(from: &Path, to: &Path) {
    for (root, _) in FOLLOWED.lock().unwrap().values_mut() {
        if root == from {
            *root = to.to_path_buf();
        }
    }
}

/// Pick up the jobs of a board that was just opened (e.g. after a restart).
pub fn resume(s: &Shared, b: &Board) {
    for g in b.index.generations.iter().filter(|g| g.status == GenerationStatus::Running) {
        follow(s, &b.root, g);
    }
}

fn poll_every() -> Duration {
    // (shorter in tests against a stand-in server)
    let ms = std::env::var("MOODBOARD_POLL_MS").ok().and_then(|v| v.parse().ok());
    Duration::from_millis(ms.unwrap_or(10_000))
}

/// Stop asking after this long (OpenRouter gives up on jobs long before).
const GIVE_UP_SECS: u64 = 24 * 3600;

fn follow(s: &Shared, root: &Path, g: &Generation) {
    let Some(job) = g.job.clone() else { return };
    {
        let mut f = FOLLOWED.lock().unwrap();
        if f.contains_key(&g.id) {
            return;
        }
        f.insert(g.id.clone(), (root.to_path_buf(), None));
    }
    let (s, g) = (s.clone(), g.clone());
    tokio::spawn(async move {
        let mut wait = poll_every();
        loop {
            tokio::time::sleep(wait).await;
            let old = board::now().saturating_sub(g.started) > GIVE_UP_SECS;
            match check(&s, &g, &job).await {
                Check::Waiting(progress) => {
                    wait = poll_every();
                    let mut f = FOLLOWED.lock().unwrap();
                    if let Some(e) = f.get_mut(&g.id).filter(|e| progress.is_some() && e.1 != progress) {
                        e.1 = progress;
                        board::bump_rev();
                    }
                }
                // Offline, rate limited, OpenRouter down…: the job goes on without us.
                Check::Trouble(_) if !old => {
                    wait = (wait * 2).min(poll_every() * 12);
                    continue;
                }
                Check::Done(bytes, cost) => return finish(&s, &g, Ok(bytes), cost).await,
                Check::Failed(msg, cost) | Check::Trouble((msg, cost)) => return finish(&s, &g, Err(msg), cost).await,
            }
            if old {
                return finish(&s, &g, Err("this video was never finished".into()), None).await;
            }
        }
    });
}

enum Check {
    Waiting(Option<u32>),
    Done(Vec<u8>, Option<f64>),
    Failed(String, Option<f64>),
    /// Couldn't find out: ask again later.
    Trouble((String, Option<f64>)),
}

/// The URL OpenRouter gave us, if it's really theirs (it gets the API key).
fn trusted(url: &str) -> bool {
    let host = |u: &str| reqwest::Url::parse(u).ok().and_then(|u| u.host_str().map(str::to_string));
    host(url).is_some_and(|h| h == "openrouter.ai" || h.ends_with(".openrouter.ai") || Some(h) == host(&api()))
}

async fn check(s: &AppState, g: &Generation, job: &Job) -> Check {
    let trouble = |m: String| Check::Trouble((m, None));
    let key = match generate::require_key(&s.app.lock().await.config) {
        Ok(k) => k,
        Err(e) => return trouble(e.1),
    };
    let id = g.openrouter_id.as_deref().unwrap_or_default();
    let poll = if trusted(&job.polling_url) { job.polling_url.clone() } else { format!("{}/videos/{id}", api()) };
    let resp = match s.http.get(&poll).bearer_auth(&key).send().await {
        Ok(r) => r,
        Err(e) => return trouble(format!("couldn't reach OpenRouter: {e}")),
    };
    let status = resp.status();
    if status == StatusCode::NOT_FOUND {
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
    let url = body["unsigned_urls"][0].as_str().filter(|u| trusted(u)).map(str::to_string)
        .unwrap_or_else(|| format!("{}/videos/{id}/content?index=0", api()));
    let trouble = |m: String| Check::Trouble((m, cost));
    let resp = match s.http.get(&url).bearer_auth(&key).timeout(Duration::from_secs(900)).send().await {
        Ok(r) => r,
        Err(e) => return trouble(format!("couldn't download the video: {e}")),
    };
    match resp.status() {
        StatusCode::GONE => return Check::Failed("the finished video was deleted before it could be downloaded".into(), cost),
        st if !st.is_success() => return trouble(format!("couldn't download the video ({st})")),
        _ => {}
    }
    match resp.bytes().await {
        Ok(b) if crate::probe::sniff_video(&b).is_some() => Check::Done(b.to_vec(), cost),
        Ok(_) => Check::Failed("the model returned something that isn't a video".into(), cost),
        Err(e) => trouble(format!("couldn't download the video: {e}")),
    }
}

/// Do something to the board in `root`, whether it's the open one or not.
fn on_board<T>(app: &mut ops::App, root: &Path, f: impl FnOnce(&mut Board) -> std::io::Result<T>) -> std::io::Result<T> {
    match app.board.as_mut().filter(|b| b.root == root) {
        Some(b) => f(b),
        None => f(&mut Board::open(root)?),
    }
}

/// Put the finished video (or why there's none) on its board.
async fn finish(s: &AppState, g: &Generation, result: Result<Vec<u8>, String>, cost: Option<f64>) {
    let mut app = s.app.lock().await;
    // (renaming and deleting boards need the lock too, so this stays right)
    let Some((root, _)) = FOLLOWED.lock().unwrap().remove(&g.id) else { return };
    if !Board::is_board(&root) {
        return;   // the board was deleted
    }
    let done = on_board(&mut app, &root, |b| {
        let Some(at) = b.index.generations.iter().position(|x| x.id == g.id) else { return Ok(()) };
        let mut rec = b.index.generations[at].clone();
        rec.duration_ms = board::now().saturating_sub(rec.started) * 1000;
        rec.cost = cost;
        match result {
            Ok(bytes) => {
                let job = rec.job.take();
                let place = job.map(|j| Place {
                    x: Some(j.x), y: Some(j.y), w: Some(j.w), font: None, caption: Some(j.caption),
                    page: b.find_page(&j.page).map(|p| p.id.clone()),   // (the page may be gone)
                    zone: None,
                }).unwrap_or_default();
                let name: String = rec.prompt.split_whitespace().take(6).collect::<Vec<_>>().join("-").to_lowercase();
                let item = b.add_media(&bytes, &name, place, None)?;
                rec.status = GenerationStatus::Ok;
                (rec.width, rec.height) = (item.iw, item.ih);
                rec.item = Some(item.id.clone());
                if let Some(it) = b.index.items.iter_mut().find(|i| i.id == item.id) {
                    it.generation = Some(rec.clone());
                }
            }
            Err(msg) => {
                // `job` stays: the board shows what went wrong there, until it's dismissed.
                rec.status = GenerationStatus::Failed;
                rec.error = Some(msg);
            }
        }
        b.index.generations[at] = rec;
        b.save()
    });
    if let Err(e) = done {
        eprintln!("warning: could not save a finished video to {}: {e}", root.display());
    }
}

/// Take a failed video's placeholder off the board (it stays in the log).
pub async fn dismiss(s: &AppState, id: &str) -> OpResult<()> {
    let mut app = s.app.lock().await;
    let b = app.board.as_mut().ok_or_else(ops::no_board)?;
    let g = b.index.generations.iter_mut().find(|g| g.id == id).ok_or_else(|| ops::not_found("no such generation"))?;
    if g.status == GenerationStatus::Running {
        return Err(bad("that video is still being made, and it can't be cancelled"));
    }
    if g.job.take().is_some() {
        b.save()?;
    }
    Ok(())
}

// ---------- REST ----------

/// List video models
///
/// The video models that can be used, with what each one can do and its price.
#[utoipa::path(get, path = "/api/videos/models", tag = "generate",
    responses(
        (status = 200, description = "Video models, the default first", body = Vec<VideoModel>),
        (status = 502, description = "OpenRouter couldn't be reached", body = ErrorOut),
    ))]
pub async fn list_models(State(s): State<Shared>) -> Result<Json<Vec<VideoModel>>, ApiError> {
    Ok(Json(models(&s).await?))
}

/// Generate a video
///
/// Starts making a video with OpenRouter, from a prompt and optionally its first
/// and last frame. Answers as soon as the job is accepted, with a record whose
/// `status` is `running`; the video is added to the open board when it's done,
/// usually after a few minutes (see `GET /api/generations`). Needs an
/// OpenRouter API key, set in the app, and is billed to that account.
#[utoipa::path(post, path = "/api/videos/generate", tag = "generate", request_body = VideoBody,
    responses(
        (status = 200, description = "The video is being made", body = Generation),
        (status = 400, description = "Empty prompt, or something the model can't do", body = ErrorOut),
        (status = 409, description = "No board is open", body = ErrorOut),
        (status = 428, description = "No OpenRouter API key is set", body = ErrorOut),
        (status = 502, description = "OpenRouter refused or couldn't be reached", body = ErrorOut),
    ))]
pub async fn generate_video(State(s): State<Shared>, Json(b): Json<VideoBody>) -> Result<Json<Generation>, ApiError> {
    // On its own task: if the browser goes away halfway, a paid job is still recorded.
    let r = tokio::spawn(async move { start(&s, b).await }).await;
    Ok(Json(r.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))??))
}

/// Dismiss a failed video
///
/// Takes a failed video's placeholder off the board. It stays in the generation log.
#[utoipa::path(delete, path = "/api/generations/{id}/placeholder", tag = "generate",
    params(("id" = String, Path, description = "Generation id")),
    responses(
        (status = 200, description = "Dismissed", body = ops::OkOut),
        (status = 400, description = "It's still being made", body = ErrorOut),
        (status = 404, description = "No such generation", body = ErrorOut),
    ))]
pub async fn dismiss_failed(
    State(s): State<Shared>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Result<Json<Value>, ApiError> {
    dismiss(&s, &id).await?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalog() -> Vec<VideoModel> {
        let param = json!([{ "type": "video", "supported_parameters": { "generate_audio": { "type": "boolean" } } }]);
        read_models(&json!({ "data": [
            { "id": "google/veo-3.1-fast", "name": "Google: Veo 3.1 Fast",
              "supported_resolutions": ["4K", "720p", "1080p"], "supported_aspect_ratios": ["16:9", "9:16"],
              "supported_durations": [8, 4, 6], "supported_frame_images": ["first_frame", "last_frame"],
              "generate_audio": true, "output_modalities": param,
              "pricing_skus": { "duration_seconds_with_audio": "0.12", "duration_seconds_with_audio_720p": "0.10",
                "duration_seconds_without_audio": "0.10", "duration_seconds_without_audio_720p": "0.08",
                "duration_seconds_with_audio_4k": "0.30", "duration_seconds_without_audio_4k": "0.25" } },
            { "id": "runway/gen-4.5", "name": "Runway: Gen-4.5",
              "supported_resolutions": ["720p"], "supported_aspect_ratios": ["16:9", "9:16"],
              "supported_durations": [2, 5, 10], "supported_frame_images": ["first_frame"],
              "generate_audio": false, "output_modalities": [{ "supported_parameters": {} }],
              "pricing_skus": { "cents_per_second_output": "12" } },
            { "id": "bytedance/seedance-2.6", "name": "ByteDance: Seedance 2.6",
              "supported_resolutions": ["720p"], "supported_aspect_ratios": ["1:1"],
              "supported_durations": [-1, 4, 5], "supported_frame_images": null,
              "pricing_skus": { "video_tokens": "0.00001" } },
            { "id": "x-ai/grok-imagine-video-1.5", "name": "SpaceXSI: Grok",
              "supported_resolutions": ["480p", "720p", "1080p"], "supported_aspect_ratios": ["16:9"],
              "supported_durations": [5], "supported_frame_images": ["first_frame", "last_frame"], "pricing_skus": {} },
            { "id": "someone/else", "name": "Not offered" },
        ] }))
    }

    #[test]
    fn reads_limits_and_prices() {
        let list = catalog();
        assert_eq!(list.len(), 4);
        let (veo, sd, rw) = (&list[0], &list[1], &list[3]);
        assert_eq!(veo.durations, [4, 6, 8]);
        assert_eq!(veo.resolutions, ["720p", "1080p", "4K"]);
        let p: Vec<_> = veo.prices.iter().map(|p| (p.per_second, p.per_second_silent)).collect();
        assert_eq!(p, [(0.10, Some(0.08)), (0.12, Some(0.10)), (0.30, Some(0.25))]);
        assert_eq!((veo.audio, rw.audio), (Audio::Optional, Audio::Never));
        assert_eq!(rw.prices[0].per_second, 0.12);
        assert_eq!(sd.durations, [4, 5]);
        assert!((sd.prices[0].per_second - 0.216).abs() < 1e-9);
    }

    #[test]
    fn checks_what_the_model_takes() {
        let list = catalog();
        let body = |f: fn(&mut VideoBody)| { let mut b = VideoBody::default(); f(&mut b); b };
        let c = choose(&list[0], &body(|_| {}), Some(0.6)).unwrap();
        assert_eq!(c, Choice { aspect: Some("9:16".into()), resolution: Some("720p".into()), seconds: Some(4), audio: Some(true) });
        assert!(choose(&list[0], &body(|b| b.duration = Some(5)), None).unwrap_err().1.contains("4, 6, 8"));
        assert!(choose(&list[0], &body(|b| b.aspect_ratio = Some("1:1".into())), None).is_err());
        assert!(choose(&list[3], &body(|b| b.audio = Some(true)), None).is_err());
        assert_eq!(choose(&list[3], &body(|_| {}), None).unwrap().audio, None);
        let frame = RefInput { item: "a".into() };
        let mut b = VideoBody { last_frame: Some(frame.clone()), ..Default::default() };
        assert!(choose(&list[0], &b, None).is_err());
        b.first_frame = Some(frame);
        assert!(choose(&list[0], &b, None).is_ok());
        assert!(choose(&list[3], &b, None).is_err());
    }

    #[test]
    fn references() {
        let list = catalog();
        let image = RefInput { item: "a".into() };
        let with = |n: usize| VideoBody { references: vec![image.clone(); n], ..Default::default() };
        assert_eq!(choose(&list[0], &with(3), None).unwrap().seconds, Some(8));   // Veo: only 8 s with references
        assert!(choose(&list[0], &VideoBody { duration: Some(4), ..with(1) }, None).is_err());
        assert!(choose(&list[0], &with(4), None).is_err());
        assert!(choose(&list[3], &with(1), None).is_err());   // Runway takes none
        assert!(choose(&list[1], &VideoBody { first_frame: Some(image.clone()), ..with(1) }, None).is_err());
        // Grok: 1080p, but not with references
        let hd = Some("1080p".to_string());
        assert!(choose(&list[2], &VideoBody { resolution: hd.clone(), ..Default::default() }, None).is_ok());
        assert!(choose(&list[2], &VideoBody { resolution: hd, ..with(1) }, None).is_err());
    }

    #[test]
    fn names_images_the_way_the_model_expects() {
        let grok = PROFILES.iter().find(|p| p.id.starts_with("x-ai/")).unwrap().references.name;
        let to = |p: &str, n, f: fn(usize) -> String| generate::name_images(p, n, f).map_err(|e| e.1);
        assert_eq!(to("@Image1 рядом с @image2, a@b.c @Ñ @", 2, up_to(0).name).unwrap(), "Image 1 рядом с Image 2, a@b.c @Ñ @");
        assert_eq!(to("@Image2's hat", 2, grok).unwrap(), "<IMAGE_1>'s hat");
        assert!(to("@Image3", 2, grok).is_err());
        assert!(to("@Image0", 2, grok).is_err());
        assert!(to("@Image1", 0, grok).is_err());
    }

    #[test]
    fn key_only_goes_to_openrouter() {
        assert!(trusted("https://eu.openrouter.ai/api/v1/videos/x"));
        assert!(!trusted("https://openrouter.ai.evil.example/api/v1/videos/x"));
    }
}
