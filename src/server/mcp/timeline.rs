use super::args::{CheckRender, CreateTimeline, EditTimeline, RenderTimeline, TimelineId, TimelineLevels, ViewTimeline};
use super::lines::Lines;
use super::reply::{picture, text};
use crate::app::{EditHow, FramesQuery, NewTimeline, RenderBody, RenderOut, Shared, TimelineView};
use crate::board::{Kind, timeline::read_ops};
use crate::error::Result;
use serde_json::Value;
use std::time::Duration;

fn warned(warnings: &[String]) -> String {
    warnings.iter().map(|w| format!("Look: {w}\n")).collect()
}

fn said(v: &TimelineView) -> String {
    format!("{}{}", v.summary, warned(&v.warnings))
}

pub async fn create(s: &Shared, a: CreateTimeline) -> Result<Value> {
    let body = NewTimeline {
        name: a.name, aspect: a.aspect, size: a.size, width: None, height: None, fps: a.fps, background: a.background,
        ops: a.ops.unwrap_or_default(), place: a.to.place(None, None, None),
    };
    let item = s.create_timeline(body).await?;
    let id = item["id"].as_str().unwrap_or_default().to_string();
    let v = s.timeline_view(&id).await?;
    Ok(text(&(super::change::rows(s, &[id]).await? + &said(&v))))
}

pub async fn get(s: &Shared, a: TimelineId) -> Result<Value> {
    let Some(key) = a.timeline else { return list(s).await };
    let v = s.timeline_since(&key, a.since).await?;
    let mut out = said(&v);
    if a.from.is_some() || a.to.is_some() {
        out = s.timeline_part(&key, a.from.unwrap_or(0.0), a.to.unwrap_or(f64::MAX)).await? + &warned(&v.warnings);
    }
    if let Some(since) = &v.since {
        out += &format!("Since revision {}:\n", since.rev);
        out += &if since.changes.is_empty() { "nothing is different\n".to_string() } else { since.changes.iter().map(|c| format!("- {c}\n")).collect() };
        for e in &since.edits {
            out += &format!("revision {}: {}\n", e.rev, e.did.join("; "));
        }
    }
    Ok(text(out.trim_end()))
}

async fn list(s: &Shared) -> Result<Value> {
    s.read(|b| {
        let all: Vec<_> = b.items().iter().filter(|i| i.kind == Kind::Timeline).collect();
        if all.is_empty() {
            return Ok(text("There are no timelines on this board."));
        }
        let lines = Lines::new(b, &all, true);
        let rows = all.iter().map(|i| {
            let what = b.timeline(&i.id).map_or_else(|e| e.msg, |(_, t)| {
                format!("{:.1} s, {} clips, {}x{}", t.duration(), t.tracks.iter().map(|k| k.clips.len()).sum::<usize>(), t.width, t.height)
            });
            format!("{}: {what}", lines.row(i))
        });
        Ok(text(&rows.collect::<Vec<_>>().join("\n")))
    }).await
}

pub async fn edit(s: &Shared, a: EditTimeline) -> Result<Value> {
    let how = EditHow { dry_run: a.dry_run, key: None, revert_to: a.revert_to };
    let out = s.edit_timeline(&a.timeline, &read_ops(a.ops)?, a.rev, how).await?;
    let mut o = if out.dry_run { "Nothing was kept: this is what the edits would make.\n".to_string() } else { String::new() };
    o += &out.did.iter().enumerate().map(|(n, d)| format!("{}. {d}\n", n + 1)).collect::<String>();
    if !out.changes.is_empty() {
        o += &format!("What's different:\n{}", out.changes.iter().map(|c| format!("- {c}\n")).collect::<String>());
    }
    Ok(text((o + &said(&out.view)).trim_end()))
}

pub async fn view(s: &Shared, a: ViewTimeline) -> Result<Value> {
    if let Some(t) = a.t {
        let (jpeg, warnings) = s.timeline_frame(&a.timeline, t, a.width.unwrap_or(960)).await?;
        return Ok(picture(&left_out(format!("The timeline at {t} s"), &warnings), &jpeg));
    }
    let times = a.times.map(|t| t.iter().map(f64::to_string).collect::<Vec<_>>().join(","));
    let q = FramesQuery { from: a.from, to: a.to, count: a.count, times, width: a.width };
    let (jpeg, times, warnings) = s.timeline_frames(&a.timeline, q).await?;
    let shown: Vec<String> = times.iter().map(|t| format!("{t:.2}")).collect();
    Ok(picture(&left_out(format!("{} frames, left to right then down, at {} s", times.len(), shown.join(", ")), &warnings), &jpeg))
}

fn left_out(label: String, warnings: &[String]) -> String {
    if warnings.is_empty() { label } else { format!("{label} (left out: {})", warnings.join("; ")) }
}

pub async fn levels(s: &Shared, a: TimelineLevels) -> Result<Value> {
    let out = s.timeline_levels(&a.timeline, a.from, a.to, a.step).await?;
    let rows: Vec<String> = out.levels.iter().map(|l| format!("{:.2} {} {}", l.t, l.rms_db, l.peak_db)).collect();
    Ok(text(format!("Peak {} dB. Every {} s: seconds, RMS dB, peak dB\n{}\n{}", out.peak_db, out.step, rows.join("\n"), warned(&out.warnings)).trim_end()))
}

pub async fn render(s: &Shared, a: RenderTimeline) -> Result<Value> {
    let started = s.start_render(&a.timeline, RenderBody { from: a.from, to: a.to, width: a.width, add_to_board: a.add_to_board }).await?;
    rendering(s, wait(s, &started.id, a.wait.unwrap_or(45)).await?).await
}

pub async fn check(s: &Shared, a: CheckRender) -> Result<Value> {
    if a.stop {
        s.stop_render(&a.render)?;
    }
    // Stopping takes a moment.
    rendering(s, wait(s, &a.render, a.wait.unwrap_or(if a.stop { 5 } else { 0 })).await?).await
}

async fn rendering(s: &Shared, r: RenderOut) -> Result<Value> {
    let mut out = format!("Render {} is {}", r.id, r.status);
    match r.status.as_str() {
        "running" => out += &format!(", {:.0}% after {:.0} s. check_render waits for it", r.progress * 100.0, r.took),
        "done" => out += &format!(": {} s of {}×{} video, in {:.0} s, at {}", r.seconds, r.width, r.height, r.took, r.url.as_deref().unwrap_or_default()),
        _ => {}
    }
    if let Some(e) = r.error.as_ref().filter(|_| r.status == "failed") { out += &format!(": {e}") }
    out.push('\n');
    if let Some(id) = r.item { out += &format!("On the board: {}", super::change::rows(s, &[id]).await?) }
    Ok(text((out + &warned(&r.warnings)).trim_end()))
}

async fn wait(s: &Shared, id: &str, secs: u64) -> Result<RenderOut> {
    let until = std::time::Instant::now() + Duration::from_secs(secs.min(50));
    loop {
        let r = s.render_status(id)?;
        if r.status != "running" || std::time::Instant::now() >= until {
            return Ok(r);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}
