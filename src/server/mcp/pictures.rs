use super::args::{ViewImages, ViewPage};
use super::lines::number;
use super::reply::{picture, text};
use crate::app::{AppState, Sheet};
use crate::board::Pick;
use crate::error::{Error, Result};
use serde_json::Value;

pub fn not_shown(sheet: &Sheet) -> String {
    if sheet.without.is_empty() { String::new() } else { format!("\nNot shown: {}", sheet.without.join("; ")) }
}

pub async fn images(s: &AppState, a: ViewImages) -> Result<Value> {
    let limit = a.limit.unwrap_or(20).clamp(1, 48);
    let from = a.from.unwrap_or(1).max(1);
    let all: Vec<String> = match a.items {
        Some(_) if a.which != Pick::default() => return Err(Error::invalid("give `items`, or filters: not both")),
        Some(keys) => keys.into_iter().map(|k| k.0).collect(),
        None => s.pictures(&a.which).await?,
    };
    if let Some(times) = a.times {
        let [id] = &all[..] else { return Err(Error::invalid(format!("`times` is for one video, and this is {} things", all.len()))) };
        return at_times(s, id, times).await;
    }
    let ids: Vec<String> = all.iter().skip(from - 1).take(limit).cloned().collect();
    if ids.is_empty() {
        return Ok(text(&if all.is_empty() { "No image or video matches.".to_string() } else { format!("There are only {}.", all.len()) }));
    }
    let sheet = s.sheet_of(&ids, limit).await?;
    s.read(|b| {
        let on: Vec<_> = sheet.shown.iter().filter_map(|id| b.item(id)).collect();
        let mut said = match (&on[..], &sheet.times[..]) {
            ([one], []) => super::lines::Lines::new(b, &on, true).row(one),
            ([one], times) => format!("{}\nIts keyframes, left to right then down, at {} s", super::lines::Lines::new(b, &on, true).row(one),
                times.iter().map(|t| super::lines::secs(*t)).collect::<Vec<_>>().join(", ")),
            _ => format!("Left to right, then down: {}", on.iter().map(|i| b.call(i)).collect::<Vec<_>>().join(", ")),
        };
        if from + ids.len() <= all.len() {
            said += &format!("\n{} to {} of {}: go on with from: {}", from, from + ids.len() - 1, number(all.len()), from + ids.len());
        }
        said += &not_shown(&sheet);
        Ok(picture(&said, &sheet.jpeg))
    }).await
}

async fn at_times(s: &AppState, id: &str, times: Vec<f64>) -> Result<Value> {
    let said = times.iter().map(|t| super::lines::secs(*t)).collect::<Vec<_>>().join(", ");
    let (jpeg, wrong) = s.video_at(id, times).await?;
    s.read(|b| {
        let i = b.find_item(id)?;
        let row = super::lines::Lines::new(b, &[i], true).row(i);
        Ok(picture(&format!("{row}\nAt {said} s, left to right then down{}", wrong.iter().map(|w| format!("\n{w}")).collect::<String>()), &jpeg))
    }).await
}

pub async fn page(s: &AppState, a: ViewPage) -> Result<Value> {
    let within = a.within;
    if within.is_some_and(|w| w[2] <= 0.0 || w[3] <= 0.0) {
        return Err(Error::invalid("`within` is x, y, width, height: its width and height are above 0"));
    }
    let page = match a.page {
        Some(p) => Some(p),
        None => s.read(|b| Ok(s.looking(b).and_then(|l| l.screen.page))).await?,
    };
    let map = s.page_map(page.as_deref(), within).await?;
    let [x, y, w, h] = map.area;
    let scale = (w.max(h) / 1568.0).max(1.0);
    let said = format!(
        "{}: {x:.0},{y:.0} {w:.0}×{h:.0} px of it, {} items, 1 px here is {scale:.1} there. Pictures are where they lie, texts are sand-coloured \
         boxes, zones outlines in their tag's colour.{}",
        map.page, number(map.items), if scale > 8.0 { " Too small to make out? Give a smaller part with `within`." } else { "" });
    Ok(picture(&said, &map.jpeg))
}
