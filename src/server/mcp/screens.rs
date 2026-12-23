//! What the user sees, told to an assistant.

use super::lines::{Lines, cut, number};
use super::overview::ago;
use super::reply::text;
use crate::app::{AppState, ScreenOut, View};
use crate::board::{Board, Item};
use serde_json::Value;

/// How many of the items in sight are listed.
const IN_SIGHT: usize = 12;
/// Of the pages open: more are only counted.
const PAGES: usize = 5;

pub async fn screens(s: &AppState) -> Value {
    let all = s.screens();
    let Some(first) = all.first() else {
        return text("The user doesn't have Filmothy open, and hasn't since it was started.");
    };
    let mut said = match (first.open, all.len()) {
        (false, _) => format!("The user doesn't have Filmothy open now. What it showed last, {}:\n", ago(first.idle)),
        (true, 1) => String::new(),
        (true, n) => format!("The user has {n} tabs with Filmothy open; the one used last comes first.\n"),
    };
    for one in all.iter().take(PAGES) {
        said += &screen(s, one).await;
        said.push('\n');
    }
    if all.len() > PAGES {
        said += &format!("… and {} more tabs\n", all.len() - PAGES);
    }
    text(said.trim_end())
}

async fn screen(s: &AppState, one: &ScreenOut) -> String {
    let when = format!("last used {}{}", ago(one.idle), if one.screen.hidden { ", behind other windows or tabs now" } else { "" });
    let Some(id) = &one.screen.board else { return format!("The list of boards ({when})") };
    s.for_user(id, s.read(|b| Ok(on_board(b, one, &when)))).await.and_then(|said| said)
        .unwrap_or_else(|_| format!("The board {id}, that's gone ({when})"))
}

fn on_board(b: &Board, one: &ScreenOut, when: &str) -> String {
    let shows = &one.screen;
    let mut out = format!("Board {} \"{}\"", b.id(), b.name());
    let page = shows.page.as_deref().and_then(|p| b.find_page(p));
    if let Some(p) = page {
        out += &format!(", page \"{}\"", p.name);
    }
    out += &format!(" ({when})\n");
    out += &selected(b, one);
    if let Some(what) = shows.search.as_deref().filter(|q| !q.trim().is_empty()) {
        out += &format!("Searching the board for: {}\n", cut(what, 200));
    }
    if let (Some(p), Some(v)) = (page, shows.view) {
        out += &in_sight(b, &p.id, v);
    }
    out.trim_end().to_string()
}

fn selected(b: &Board, one: &ScreenOut) -> String {
    let shows = &one.screen;
    if let Some(i) = shows.selected.as_deref().and_then(|id| b.find_item(id).ok()) {
        let mut out = format!("Selected: {}\n", Lines::new(b, &[i], true).row(i));
        if shows.writing {
            out += "They're writing in it right now: leave its text alone\n";
        }
        if let Some(t) = &shows.timeline {
            out += &format!("In that timeline, the playhead is at {} s", super::lines::secs(t.at));
            if !t.clips.is_empty() { out += &format!(", selected clips: {}", t.clips.join(", ")) }
            out.push('\n');
        }
        return out;
    }
    let zone = shows.zone.as_deref().and_then(|id| b.zones().iter().find(|z| z.id == id));
    match zone.and_then(|z| Some((z, b.find_tag(&z.tag)?))) {
        Some((z, tag)) => format!("Selected: the zone {} (id {}) at {:.0},{:.0} {:.0}×{:.0}\n", tag.name, z.id, z.x, z.y, z.w, z.h),
        None => "Nothing is selected\n".into(),
    }
}

/// The items nearest to the middle of what they see.
fn in_sight(b: &Board, page: &str, v: View) -> String {
    let at = format!("{:.0},{:.0} {:.0}×{:.0}", v.x, v.y, v.w, v.h);
    let from_middle = |i: &Item| {
        let (x, y) = b.middle(i);
        ((x - v.x - v.w / 2.0).abs(), (y - v.y - v.h / 2.0).abs(), i.w / 2.0, y - i.y)
    };
    let seen = |i: &&Item| { let (x, y, w, h) = from_middle(i); i.page == page && x < w + v.w / 2.0 && y < h + v.h / 2.0 };
    let mut seen: Vec<&Item> = b.items().iter().filter(seen).collect();
    if seen.is_empty() {
        return format!("In sight: {at}, an empty part of the page\n");
    }
    let off = |i: &Item| { let (x, y, ..) = from_middle(i); x.hypot(y) };
    seen.sort_by(|a, b| off(a).total_cmp(&off(b)));
    let count = seen.len();
    seen.truncate(IN_SIGHT);
    let lines = Lines::new(b, &seen, true);
    let rows: Vec<String> = seen.iter().map(|i| lines.row(i)).collect();
    let which = match count {
        1 => "1 item".to_string(),
        n if n > seen.len() => format!("{} items, the {IN_SIGHT} nearest to its middle", number(n)),
        n => format!("{n} items, from its middle outwards"),
    };
    format!("In sight: {at} (view_page with that as `within` draws it), {which}:\n{}\n", rows.join("\n"))
}
