//! Choosing what to ask a video model for: what was asked, checked against
//! what the model can do, with its defaults for the rest.

use super::RefInput;
use crate::board::Place;
use crate::error::{Error, Result};
use crate::openrouter::videos::{Audio, DEFAULT_RESOLUTION, DEFAULT_SECONDS, VideoModel};
use serde::Deserialize;
use utoipa::ToSchema;
use super::ratio;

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

/// What's asked of the model, checked against what it can do.
#[derive(Debug, PartialEq)]
pub struct Choice {
    pub aspect: Option<String>,
    pub resolution: Option<String>,
    pub seconds: Option<u32>,
    /// Only for models where it's a choice.
    pub audio: Option<bool>,
}

/// `shape` is the first frame's width / height.
pub fn choose(m: &VideoModel, b: &VideoBody, shape: Option<f64>) -> Result<Choice> {
    let name = m.name.split_once(": ").map_or(m.name.as_str(), |(_, n)| n);
    let given = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty() && *v != "auto").map(str::to_string);
    let pick = |what: &str, v: String, list: &[String]| match list.iter().find(|x| x.eq_ignore_ascii_case(&v)) {
        Some(x) => Ok(x.clone()),
        None => Err(Error::invalid(format!("{name} can't make {what} {v} — it takes {}", list.join(", ")))),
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
            return Err(Error::invalid(format!("with reference images, {name} only makes {}-second videos", only.unwrap_or(d))));
        }
        None if only.is_some() => only,
        Some(d) if m.durations.contains(&d) => Some(d),
        Some(d) => {
            let list: Vec<String> = m.durations.iter().map(u32::to_string).collect();
            return Err(Error::invalid(format!("{name} can't make a {d}-second video — it takes {} seconds", list.join(", "))));
        }
        None => m.durations.iter().min_by_key(|d| d.abs_diff(DEFAULT_SECONDS)).copied(),
    };
    let audio = match (m.audio, b.audio) {
        (Audio::Optional, a) => Some(a.unwrap_or(true)),
        (Audio::Always, Some(false)) => return Err(Error::invalid(format!("{name} always makes videos with sound"))),
        (Audio::Never, Some(true)) => return Err(Error::invalid(format!("{name} makes videos without sound"))),
        _ => None,
    };
    check_images(m, b, name)?;
    Ok(Choice { aspect, resolution, seconds, audio })
}

/// Whether the model takes the images given, as they're given.
fn check_images(m: &VideoModel, b: &VideoBody, name: &str) -> Result<()> {
    let refs = b.references.len();
    if refs > 0 && (b.first_frame.is_some() || b.last_frame.is_some()) {
        return Err(Error::invalid("use either first/last frames or reference images — a video can't take both"));
    }
    if refs > 0 && m.max_references == 0 {
        return Err(Error::invalid(format!("{name} doesn't take reference images, only a first frame{}", if m.last_frame { " and a last one" } else { "" })));
    }
    if refs > m.max_references as usize {
        return Err(Error::invalid(format!("{name} takes at most {} reference images", m.max_references)));
    }
    if b.last_frame.is_some() && b.first_frame.is_none() {
        return Err(Error::invalid("a last frame needs a first frame too"));
    }
    if b.first_frame.is_some() && !m.first_frame {
        return Err(Error::invalid(format!("{name} can't start from an image{}", if m.max_references > 0 { ", it only takes reference images" } else { "" })));
    }
    if b.last_frame.is_some() && !m.last_frame {
        return Err(Error::invalid(format!("{name} can't end on a given image — it only takes a first frame")));
    }
    Ok(())
}
