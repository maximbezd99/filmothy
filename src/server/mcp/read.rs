//! What's on the board, told to an assistant.

use super::args::{GetBoard, GetItems, SearchBoard};
use super::lines::{Lines, kinds, number};
use super::{overview, reply::text};
use crate::app::{AppState, Hit, in_order};
use crate::board::{Board, Gone, Item, ItemKey, Kind, Page, Pick, Which, age, pick};
use crate::error::{Error, Result};
use serde_json::Value;

/// Of a list of items, in characters: about 5,000 tokens.
const ROOM: usize = 12_000;
/// Of items asked for one by one: whole texts and prompts.
const ROOM_WHOLE: usize = 40_000;
/// How many alike to list after those that have the very words.
const ALSO: usize = 5;
/// Pictures score this for anything.
const UNRELATED: f64 = 0.2;

pub async fn board(s: &AppState, a: GetBoard) -> Result<Value> {
    let running = s.generations().await.map_or(0, |g| g.running);
    s.read(|b| {
        let mut said = overview::board(b, Some(s.clock.now()), a.find.as_deref());
        if running > 0 {
            said += &format!("Being generated now: {running} (check_generation)\n");
        }
        if let Some(at) = overview::user_at(b, s.looking(b)) {
            said += &at;
            said.push('\n');
        }
        if let Some(since) = a.since {
            let news = s.told(b, since);
            said += &match news.is_empty() {
                true => format!("Nobody else changed anything since revision {since}.\n"),
                false => format!("Since revision {since}:\n{}\n", as_fits(&news)),
            };
        }
        Ok(text(said.trim_end()))
    }).await
}

fn as_fits(news: &[String]) -> String {
    let mut out = String::new();
    for (n, line) in news.iter().enumerate() {
        if n > 0 && out.len() + line.len() > ROOM {
            return format!("{out}… and {} more changes: too many to say, so read what you need again", number(news.len() - n));
        }
        out += line;
        out.push('\n');
    }
    out.trim_end().to_string()
}

pub async fn items(s: &AppState, a: GetItems) -> Result<Value> {
    if let Some(keys) = a.items {
        if a.which != Pick::default() || a.trash {
            return Err(Error::invalid("give `items`, or filters: not both"));
        }
        return s.read(|b| whole(s, b, &keys)).await;
    }
    let from = a.from.map(|f| f.max(1));
    if a.trash {
        return s.read(|b| trashed(b, a.which, from.unwrap_or(1))).await;
    }
    s.read(|b| list(s, b, &a.which, from, a.full, a.newest)).await
}

fn whole(s: &AppState, b: &Board, keys: &[ItemKey]) -> Result<Value> {
    if keys.is_empty() {
        return Err(Error::invalid("`items` is empty: give the items' numbers"));
    }
    let found: Vec<&Item> = keys.iter().map(|k| b.find_item(k)).collect::<Result<_>>()?;
    let lines = Lines::new(b, &found, true);
    let mut out = String::new();
    for (n, i) in found.iter().enumerate() {
        let one = lines.whole(i);
        if n > 0 && out.len() + one.len() > ROOM_WHOLE {
            let rest: Vec<String> = found[n..].iter().map(|i| format!("#{}", i.n)).collect();
            out += &format!("\n\n… and {} more, that didn't fit: {}", rest.len(), rest.join(" "));
            break;
        }
        if n > 0 { out += "\n\n" }
        out += &one;
    }
    s.shown(b, lines.read());
    Ok(text(&out))
}

fn list(s: &AppState, b: &Board, q: &Pick, from: Option<usize>, full: bool, newest: bool) -> Result<Value> {
    let found = pick(b, q)?;
    let mut items = found.items;
    in_order(b, &mut items, newest);
    let left_out = left_out(found.left_out.iter().map(|(t, n)| (t.name.as_str(), *n)));
    let one_page = found.page.as_ref().or_else(|| b.find_page(&items.first()?.page).filter(|p| items.iter().all(|i| i.page == p.id)));
    let on = one_page.map_or(String::new(), |p| format!(" on {}", p.name));
    let zones = match (Pick { page: None, tag: None, all: false, ..q.clone() }) == Pick::default() && from.is_none_or(|f| f == 1) {
        true => overview::zones(b, found.page.as_ref(), q.tag.as_deref()),
        false => String::new(),
    };
    if items.is_empty() {
        let said = format!("Nothing{on} matches{}{left_out}\n{zones}", if q.narrows() { "" } else { ": the board is empty" });
        return Ok(text(said.trim_end()));
    }
    let mut lines = Lines::new(b, &items, newest && found.page.is_none()).without_tag(q.tag.as_deref());
    if full {
        lines = lines.whole_texts();
    }
    let start = from.unwrap_or(1) - 1;
    if start >= items.len() {
        return Err(Error::invalid(format!("there are only {} items{on}: `from` is at most that", items.len())));
    }
    let (rows, end) = rows(&lines, &items, start, if full { ROOM_WHOLE } else { ROOM }, newest);
    let whole_page = Pick { page: None, all: false, ..q.clone() } == Pick::default();
    let parts = |p: &Page| b.zones().iter().filter(|z| z.page == p.id).count() + b.sections(&p.id).len();
    if from.is_none() && !newest && end < items.len() && whole_page && found.page.as_ref().is_none_or(|p| parts(p) > 1) {
        return Ok(text(&match &found.page {
            Some(p) => overview::page(b, p, &items) + &left_out,
            None => format!("{} items: too many to list at once. Say which `page`, or what to look for.\n{}",
                number(items.len()), overview::board(b, None, None)),
        }));
    }
    let mut out = format!("{}{on}", kinds(&items));
    if start > 0 || end < items.len() {
        out += &format!(": {} to {} of {}", number(start + 1), number(end), number(items.len()));
    }
    if items.iter().any(|i| i.kind == Kind::Text) {
        out += &format!(". Texts are {:.0}px unless it says otherwise", lines.usual_font);
    }
    s.shown(b, lines.read());
    out.push('\n');
    out += &zones;
    out += &rows;
    if end < items.len() {
        out += &format!("… {} more: go on with from: {}, or ask for less", number(items.len() - end), end + 1);
    }
    Ok(text((out.trim_end().to_string() + &left_out).trim_end()))
}

/// From `start` as many as fit. -> also the place after the last.
fn rows<'a>(lines: &Lines<'a>, items: &[&'a Item], start: usize, room: usize, newest: bool) -> (String, usize) {
    let (mut out, mut page, mut when) = (String::new(), "", String::new());
    let pages = !newest && items.iter().any(|i| i.page != items[0].page);
    for (n, i) in items.iter().enumerate().skip(start) {
        let mut row = lines.row(i);
        if pages && page != i.page {
            row = format!("{}:\n{row}", lines.page_name(&i.page));
            page = &i.page;
        }
        if newest && i.added > 0 && age(i.added) != when {
            when = age(i.added);
            row = format!("Added {when}:\n{row}");
        }
        if n > start && out.len() + row.len() > room {
            return (out, n);
        }
        out += &row;
        out.push('\n');
    }
    (out, items.len())
}

fn left_out<'a>(all: impl Iterator<Item = (&'a str, usize)>) -> String {
    let said: Vec<String> = all.map(|(t, n)| format!("{} tagged {t}", number(n))).collect();
    if said.is_empty() { return String::new() }
    format!("\nLeft out, as their tag is marked skip: {} (ask for that tag, or all: true)", said.join(", "))
}

fn trashed(b: &Board, q: Pick, from: usize) -> Result<Value> {
    let all: Vec<&Gone<Item>> = b.in_trash(&Which::Pick(Box::new(q)))?;
    if all.is_empty() {
        return Ok(text("Nothing in the trash matches."));
    }
    let mut out = format!("{} in the trash, the last deleted first. Put them back with edit_board: {{\"op\":\"restore\",\"items\":[…]}}\n", number(all.len()));
    for (n, g) in all.iter().enumerate().skip(from - 1) {
        let said = b.words_of(&b.as_trashed(g));
        let page = b.find_page(&g.was.page).map_or("a page that's gone", |p| &p.name);
        let row = format!("#{} {} from {page} {} deleted {}\n", g.was.n, super::lines::kind_name(g.was.kind),
            super::lines::quoted(&said, 100), age(g.at));
        if out.len() + row.len() > ROOM {
            out += &format!("… {} more: go on with from: {}", number(all.len() - n), n + 1);
            break;
        }
        out += &row;
    }
    Ok(text(out.trim_end()))
}

pub async fn search(s: &AppState, a: SearchBoard) -> Result<Value> {
    let limit = a.limit.unwrap_or(15).clamp(1, 100);
    let among = Pick { page: a.page, kind: a.kind, tag: a.tag, ..Default::default() };
    let words = s.with_words(&a.query, &among).await?;
    let exact = words.phrase.len() + words.each.len();
    // What it's about matters when the words themselves say too little.
    let more = if words.phrase.is_empty() { limit } else { ALSO.min(limit) };
    let like = if exact < limit { Some(s.search(&a.query, more.min(limit - exact), &among).await) } else { None };
    s.read(|b| {
        let mut out = String::new();
        let q = super::lines::quoted(&a.query, 80);
        for (what, ids) in [("have", &words.phrase), ("have each word of", &words.each), ("were generated with a prompt that has", &words.prompt)] {
            out += &found(b, &format!("{} {what} {q}", number(ids.len())), ids, limit);
        }
        if words.phrase.is_empty() && words.each.is_empty() {
            out += &format!("Nothing has the words {q} in its text or caption.\n");
        }
        for (what, names) in [("Pages", &words.pages), ("Tags", &words.tags)] {
            if !names.is_empty() { out += &format!("{what} called that: {}\n", names.iter().take(20).cloned().collect::<Vec<_>>().join(", ")) }
        }
        if words.left_out > 0 {
            out += &format!("({} items weren't looked at, as their tag is marked skip: ask for that tag)\n", number(words.left_out));
        }
        match &like {
            Some(Ok(l)) => out += &alike(b, l, &words.phrase),
            Some(Err(e)) => out += &format!("Only words were looked for, not what things show: {}", e.msg),
            None => {}
        }
        Ok(text(out.trim_end()))
    }).await
}

fn found(b: &Board, what: &str, ids: &[String], limit: usize) -> String {
    if ids.is_empty() { return String::new() }
    let items: Vec<&Item> = ids.iter().filter_map(|id| b.item(id)).collect();
    let lines = Lines::new(b, &items, true);
    let mut out = format!("{what}:\n");
    for i in items.iter().take(limit) {
        out += &lines.row(i);
        out.push('\n');
    }
    if ids.len() > limit { out += &format!("… {} more (get_items with `text` lists them all)\n", number(ids.len() - limit)) }
    out
}

fn alike(b: &Board, l: &crate::app::SearchOut, but: &[String]) -> String {
    let mut out = String::new();
    let list = |what: &str, hits: &[Hit]| {
        let hits: Vec<(&Hit, &Item)> = hits.iter().filter(|h| h.score > UNRELATED && !but.contains(&h.id)).filter_map(|h| Some((h, b.item(&h.id)?))).collect();
        if hits.is_empty() { return String::new() }
        let lines = Lines::new(b, &hits.iter().map(|h| h.1).collect::<Vec<_>>(), true);
        let rows: Vec<String> = hits.iter().map(|(h, i)| {
            format!("{:.2} {}{}", h.score, lines.row(i), h.at.map_or(String::new(), |t| format!(", at {t:.1} s in it")))
        }).collect();
        format!("{what}\n{}\n", rows.join("\n"))
    };
    out += &list("Pictures that show something like it, closest first (0.5 is very close; look at them to be sure):", &l.pictures);
    out += &list("Texts about something like it, closest first:", &l.texts);
    if l.searchable < l.items {
        let why = l.problem.as_ref().map_or("the rest are still being made searchable".to_string(), Clone::clone);
        out += &format!("({} of {} items can be found by what they show or are about: {why})", number(l.searchable), number(l.items));
    }
    out
}
