use super::args::{CheckGeneration, GenerateImage, GenerateVideo, ImageAsked, ListGenerations, ListModels, MediaKind};
use super::lines::{cut, number};
use super::pictures::not_shown;
use super::reply::{picture, text};
use crate::app::{AppState, Audio, GenerateBody, GenerationOut, ImageModel, RefInput, Shared, Together, VideoBody, seen_through};
use crate::board::{GenerationStatus, ItemKey, Media, Place, Words, now};
use crate::error::{Error, Result};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::Instant;

const AT_ONCE: usize = 12;

fn refs(keys: Vec<ItemKey>) -> Vec<RefInput> {
    keys.into_iter().map(|k| RefInput { item: k }).collect()
}

pub async fn images(s: &Shared, mut a: GenerateImage) -> Result<Value> {
    let until = Instant::now() + s.settings.patience;
    let model = s.image_model(a.model.as_deref()).await?;
    if let Some(who) = &a.character {
        if !a.images.is_empty() {
            return Err(Error::invalid("give `images`, or a `character`: not both"));
        }
        let c = s.character_view(&s.item_id(who).await?).await?;
        a.images.push(ImageAsked { prompt: c.prompt, caption: Some(c.name).filter(|n| !n.is_empty()) });
        // The sheet's own is only a wish: a model without it chooses.
        let made = |r: &String| model.as_ref().is_none_or(|m| m.aspect_ratios.contains(r));
        a.aspect_ratio = a.aspect_ratio.or(Some(c.aspect_ratio).filter(made));
    }
    if a.images.is_empty() || a.images.len() > AT_ONCE {
        return Err(Error::invalid(format!("`images` has one entry for each image to make: 1 to {AT_ONCE}")));
    }
    if let (Some(ratio), Some(m)) = (&a.aspect_ratio, &model) {
        check_ratio(m, ratio)?;
    }
    let references = refs(a.references);
    let bodies = a.images.into_iter().map(|i| GenerateBody {
        prompt: i.prompt, model: a.model.clone(), aspect_ratio: a.aspect_ratio.clone(), references: references.clone(),
        wait: Some(false), title: None, place: Place { caption: i.caption, ..Default::default() },
    }).collect();
    let (me, lay) = (s.clone(), Together { to: a.to, width: a.width, columns: a.columns });
    // What's paid for is recorded even if the caller hangs up.
    let started = seen_through(async move { me.start_images(bodies, Some(lay)).await }).await?;
    follow(s, started.into_iter().map(|g| g.id).collect(), until).await
}

fn check_ratio(m: &ImageModel, ratio: &str) -> Result<()> {
    if m.aspect_ratios.iter().any(|r| r == ratio) {
        return Ok(());
    }
    Err(Error::invalid(match m.aspect_ratios.len() {
        0 => format!("{} chooses the aspect ratio itself: leave `aspect_ratio` out, or choose another model", m.id),
        _ => format!("{} doesn't make {ratio}: it has {}", m.id, m.aspect_ratios.join(", ")),
    }))
}

pub async fn video(s: &Shared, a: GenerateVideo) -> Result<Value> {
    let frame = |k: Option<ItemKey>| k.map(|k| RefInput { item: k });
    let body = VideoBody {
        prompt: a.prompt, model: a.model, aspect_ratio: a.aspect_ratio, resolution: a.resolution, duration: a.duration, audio: a.audio,
        first_frame: frame(a.first_frame), last_frame: frame(a.last_frame), references: refs(a.references),
        place: a.to.place(a.width, None, a.caption),
    };
    let me = s.clone();
    let g = seen_through(async move { me.start_video(body).await }).await?;
    let what: Vec<String> = [g.seconds.map(|d| format!("{d} s")), g.resolution, g.aspect_ratio, g.audio.map(|a| if a { "with sound" } else { "silent" }.into())]
        .into_iter().flatten().collect();
    Ok(text(&format!("{} started with {} ({}). It takes a few minutes and lands on the board by itself; check_generation waits for it.",
        g.id, g.model, what.join(", "))))
}

/// Waits for them, and says how each went, with the pictures that came.
async fn follow(s: &AppState, ids: Vec<String>, until: Instant) -> Result<Value> {
    let all = loop {
        let rev = s.clock.now();
        let all = match s.generations().await {
            Ok(all) => all,
            Err(e) => return Ok(text(&format!("{}.\nWhat was started goes on being made, and lands on its own board: don't ask for it again.", e.msg))),
        };
        let mine: Vec<GenerationOut> = all.generations.into_iter().filter(|o| ids.contains(&o.generation.id)).collect();
        if let Some(id) = ids.iter().find(|id| !mine.iter().any(|o| o.generation.id == **id)) {
            return Err(Error::not_found(format!("there's no generation {id} on this board (see list_generations)")));
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || mine.iter().all(|o| o.generation.status != GenerationStatus::Running) {
            break mine;
        }
        s.clock.changed(rev, left).await;
    };
    let mut order = all;
    order.sort_by_key(|o| ids.iter().position(|id| *id == o.generation.id));
    let mut said = lines(s, &order, false).await?;
    if order.iter().any(|o| o.generation.status == GenerationStatus::Running) {
        said += "Still being made: check_generation waits for them.\n";
    }
    let in_the_way: Vec<Value> = order.iter().map(|o| &o.generation).filter(|g| g.status == GenerationStatus::Failed && g.job.is_some())
        .map(|g| json!({ "op": "dismiss", "generation": g.id })).collect();
    if !in_the_way.is_empty() {
        said += &format!("What failed keeps its place on the board, so the next one lands beside it. To free it first: edit_board {}\n", json!(in_the_way));
    }
    let made: Vec<String> = order.iter().filter(|o| o.on_board && o.generation.media == Media::Image).filter_map(|o| o.generation.item.clone()).collect();
    if made.is_empty() {
        return Ok(text(said.trim_end()));
    }
    Ok(match s.sheet_of(&made, made.len()).await {
        Ok(sheet) => picture(&(said.trim_end().to_string() + &not_shown(&sheet)), &sheet.jpeg),
        Err(e) => text(&format!("{said}Not shown: {}", e.msg)),
    })
}

async fn lines(s: &AppState, all: &[GenerationOut], full: bool) -> Result<String> {
    s.read(|b| Ok(all.iter().map(|o| {
        let g = &o.generation;
        let mut l = format!("{} {}", g.id, if g.media == Media::Video { "video" } else { "image" });
        l += &match (g.status, g.item.as_ref().and_then(|id| b.item(id))) {
            (GenerationStatus::Running, _) => {
                let far = s.video_progress(&g.id).map_or(String::new(), |p| format!(" {p}%"));
                format!(" running{far}, {} s so far", now().saturating_sub(g.started))
            }
            (GenerationStatus::Failed, _) => format!(" failed: {}", g.error.as_deref().unwrap_or("no reason was given")),
            (_, Some(i)) => {
                let (r, page) = (b.rect(i), b.find_page(&i.page).map_or("", |p| &p.name));
                format!(" done: {} on {page}, {:.0},{:.0} {:.0}×{:.0}", b.call(i), i.x, i.y, i.w, r.y1 - r.y0)
            }
            (_, None) => " done, but deleted since".into(),
        };
        l += &format!("; {}", g.model);
        if let Some(a) = &g.aspect_ratio { l += &format!(" {a}") }
        if let Some(w) = g.narrowed_from {
            l += &format!("; made narrower than the {w:.0} px asked for: it came out tall, and would have covered what's below");
        }
        if let Some(c) = g.cost { l += &format!(", ${c}") }
        let prompt = g.prompt.trim();
        l + &format!("; prompt: {}\n", if full { prompt.to_string() } else { cut(&prompt.replace('\n', " "), 80) })
    }).collect())).await
}

pub async fn check(s: &AppState, a: CheckGeneration) -> Result<Value> {
    let ids = if a.ids.is_empty() {
        s.generations().await?.generations.into_iter().map(|o| o.generation).filter(|g| g.status == GenerationStatus::Running).map(|g| g.id).collect()
    } else {
        a.ids
    };
    if ids.is_empty() {
        return Ok(text("Nothing is being generated now (list_generations has what was made)."));
    }
    follow(s, ids, Instant::now() + Duration::from_secs(a.wait.unwrap_or(45)).min(s.settings.patience)).await
}

pub async fn list(s: &AppState, a: ListGenerations) -> Result<Value> {
    let g = s.generations().await?;
    let like = a.text.as_deref().map(str::trim).filter(|t| !t.is_empty()).map(Words::phrase);
    let found: Vec<GenerationOut> = g.generations.into_iter().filter(|o| like.as_ref().is_none_or(|w| w.is_in(&o.generation.prompt))).collect();
    let limit = a.limit.unwrap_or(20).clamp(1, 200);
    let mut said = format!("{} generated on this board ({} failed, {} running), ${:.2} in all\n", number(g.count), g.failed, g.running, g.total_cost);
    if like.is_some() {
        said += &format!("{} with that in their prompt\n", number(found.len()));
    }
    said += &lines(s, &found[..found.len().min(limit)], a.full).await?;
    if found.len() > limit {
        said += &format!("… {} older ones: a larger `limit`, or `text`", number(found.len() - limit));
    }
    Ok(text(said.trim_end()))
}

pub async fn models(s: &AppState, a: ListModels) -> Result<Value> {
    let find = a.find.unwrap_or_default().to_lowercase();
    let has = |id: &str, name: &str| id.to_lowercase().contains(&find) || name.to_lowercase().contains(&find);
    let rows: Vec<String> = match a.kind {
        MediaKind::Image => s.image_models().await?.iter().filter(|m| has(&m.id, &m.name) && (!a.references || m.max_references > 0)).map(|m| {
            let mut l = format!("{} ({})", m.id, m.name);
            if let Some(p) = &m.price { l += &format!(": {}${} an image", if p.varies { "from " } else { "" }, (p.per_image * 1e5).round() / 1e5) }
            if !m.aspect_ratios.is_empty() { l += &format!("; {}", m.aspect_ratios.join(" ")) }
            match (m.min_references, m.max_references) {
                (_, 0) => {}
                (0, n) => l += &format!("; up to {n} references"),
                (min, n) => l += &format!("; {min} to {n} references (it edits images)"),
            }
            l
        }).collect(),
        MediaKind::Video => s.video_models().await?.iter().filter(|m| has(&m.id, &m.name) && (!a.references || m.max_references > 0))
            .map(video_model).collect(),
    };
    Ok(text(&if rows.is_empty() { "No model matches.".to_string() } else { rows.join("\n") }))
}

fn video_model(m: &crate::app::VideoModel) -> String {
    let mut l = format!("{} ({})", m.id, m.name);
    let seconds: Vec<String> = m.durations.iter().map(u32::to_string).collect();
    l += &format!(": {} s; {}; {}", seconds.join(" "), m.resolutions.join(" "), m.aspect_ratios.join(" "));
    l += match m.audio { Audio::Always => "; always with sound", Audio::Never => "; silent", Audio::Optional => "; with sound or without" };
    if m.first_frame { l += if m.last_frame { "; takes a first and a last frame" } else { "; takes a first frame" } }
    if m.max_references > 0 { l += &format!("; up to {} references", m.max_references) }
    let mut then = vec![];
    if m.reference_resolutions.len() < m.resolutions.len() { then.push(m.reference_resolutions.join(" ")) }
    if let Some(s) = m.reference_seconds { then.push(format!("{s} s at most")) }
    if m.max_references > 0 && !then.is_empty() { l += &format!(" (then {})", then.join(", ")) }
    let prices: Vec<String> = m.prices.iter().map(|p| format!("{} ${}", p.resolution, (p.per_second * 1e4).round() / 1e4)).collect();
    if !prices.is_empty() { l += &format!("; a second costs {}", prices.join(", ")) }
    l
}
