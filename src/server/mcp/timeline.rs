use super::args::{CheckRender, CreateTimeline, EditTimeline, RenderTimeline, TimelineId, TimelineLevels, ViewTimeline};
use super::present::text_result;
use crate::app::{EditHow, FramesQuery, NewTimeline, RenderBody, RenderOut, Shared};
use crate::board::Place;
use crate::board::timeline::read_ops;
use crate::error::Result;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use std::time::Duration;

pub async fn create(s: &Shared, a: CreateTimeline) -> Result<Value> {
    let place = Place { x: a.x, y: a.y, page: a.page, zone: a.zone, ..Default::default() };
    let body = NewTimeline {
        name: a.name, aspect: a.aspect, size: a.size, width: None, height: None, fps: a.fps, background: a.background,
        ops: a.ops.unwrap_or_default(), place,
    };
    let item = s.create_timeline(body).await?;
    let id = item["id"].as_str().unwrap_or_default().to_string();
    let v = s.timeline_view(&id).await?;
    Ok(text_result(&json!({
        "id": id, "rev": v.timeline.timeline.rev, "summary": v.summary, "warnings": v.warnings,
        "x": item["x"], "y": item["y"], "page": item["page"],
    })))
}

pub async fn get(s: &Shared, a: TimelineId) -> Result<Value> {
    let Some(id) = a.id else {
        return Ok(text_result(&json!({ "timelines": s.timelines().await? })));
    };
    let v = s.timeline_since(&id, a.since).await?;
    let mut more = json!({ "timeline": v.timeline, "gaps": v.gaps, "warnings": v.warnings });
    if let Some(since) = &v.since {
        more["since"] = json!(since);
    }
    Ok(json!({ "content": [
        { "type": "text", "text": v.summary },
        { "type": "text", "text": serde_json::to_string(&more).unwrap() },
    ] }))
}

pub async fn edit(s: &Shared, a: EditTimeline) -> Result<Value> {
    let how = EditHow { dry_run: a.dry_run, key: None, revert_to: a.revert_to };
    let out = s.edit_timeline(&a.id, &read_ops(a.ops)?, a.rev, how).await?;
    let v = out.view;
    let mut said = json!({
        "did": out.did, "changes": out.changes, "rev": v.timeline.timeline.rev, "duration": v.timeline.duration,
        "summary": v.summary, "warnings": v.warnings,
    });
    if out.dry_run {
        said["dry_run"] = json!("nothing was kept: this is what the edits would make");
    }
    Ok(text_result(&said))
}

pub async fn view(s: &Shared, a: ViewTimeline) -> Result<Value> {
    if let Some(t) = a.t {
        let (jpeg, warnings) = s.timeline_frame(&a.id, t, a.width.unwrap_or(960)).await?;
        let mut label = format!("Timeline {} at {t} s", a.id);
        if !warnings.is_empty() {
            label += &format!(" (left out: {})", warnings.join("; "));
        }
        return Ok(json!({ "content": [{ "type": "text", "text": label }, { "type": "image", "data": B64.encode(jpeg), "mimeType": "image/jpeg" }] }));
    }
    let times = a.times.map(|t| t.iter().map(f64::to_string).collect::<Vec<_>>().join(","));
    let q = FramesQuery { from: a.from, to: a.to, count: a.count, times, width: a.width };
    let (jpeg, times, warnings) = s.timeline_frames(&a.id, q).await?;
    let shown: Vec<String> = times.iter().map(|t| format!("{:.2}", t)).collect();
    let mut label = format!("Timeline {}: {} frames, left to right then down, at {} s", a.id, times.len(), shown.join(", "));
    if !warnings.is_empty() {
        label += &format!(" (left out: {})", warnings.join("; "));
    }
    Ok(json!({ "content": [{ "type": "text", "text": label }, { "type": "image", "data": B64.encode(jpeg), "mimeType": "image/jpeg" }] }))
}

pub async fn levels(s: &Shared, a: TimelineLevels) -> Result<Value> {
    let out = s.timeline_levels(&a.id, a.from, a.to, a.step).await?;
    let lines: Vec<String> = out.levels.iter().map(|l| format!("{:.2}s rms {} peak {}", l.t, l.rms_db, l.peak_db)).collect();
    Ok(text_result(&json!({ "peak_db": out.peak_db, "step": out.step, "levels_db": lines, "warnings": out.warnings })))
}

pub async fn render(s: &Shared, a: RenderTimeline) -> Result<Value> {
    let started = s.start_render(&a.id, RenderBody { from: a.from, to: a.to, width: a.width, add_to_board: a.add_to_board }).await?;
    Ok(text_result(&json!(wait(s, &started.id, a.wait.unwrap_or(60)).await?)))
}

pub async fn check(s: &Shared, a: CheckRender) -> Result<Value> {
    if a.stop {
        s.stop_render(&a.id)?;
    }
    Ok(text_result(&json!(wait(s, &a.id, a.wait.unwrap_or(0)).await?)))
}

async fn wait(s: &Shared, id: &str, secs: u64) -> Result<RenderOut> {
    let until = std::time::Instant::now() + Duration::from_secs(secs.min(300));
    loop {
        let r = s.render_status(id)?;
        if r.status != "running" || std::time::Instant::now() >= until {
            return Ok(r);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
