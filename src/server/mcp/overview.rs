//! The board and its pages from above: what's there, without listing it.

use super::lines::{cut, kinds, number};
use crate::app::ScreenOut;
use crate::board::{Board, Item, Kind, Map, Page, Words, Zone, age, nearest};

/// What a list may take, in characters, before the rest of it is only counted.
const PAGES: usize = 7000;
const PAGES_IN_DETAIL: usize = 40;
const TAGS: usize = 3000;
const ZONES: usize = 40;
const HEADINGS: usize = 60;

pub fn ago(secs: u64) -> String {
    match secs {
        0..=2 => "just now".into(),
        3..=90 => format!("{secs} s ago"),
        91..=5400 => format!("{} min ago", secs / 60),
        _ => format!("{} h ago", secs / 3600),
    }
}

/// Where the user is on this board, if they have it open.
pub fn user_at(b: &Board, looking: Option<ScreenOut>) -> Option<String> {
    let ScreenOut { screen, idle, .. } = looking?;
    let page = b.find_page(screen.page.as_deref()?)?;
    let mut s = format!("The user is on the page {}", page.name);
    if let Some(i) = screen.selected.as_deref().and_then(|id| b.find_item(id).ok()) {
        s += &format!(", has selected {} {}", super::lines::kind_name(i.kind), b.call(i));
    }
    if let Some(v) = screen.view {
        s += &format!(", and sees {:.0},{:.0} {:.0}×{:.0} of it", v.x, v.y, v.w, v.h);
    }
    Some(format!("{s} ({}; get_user_screen says more)", ago(idle)))
}

struct Counted<'a> {
    page: &'a Page,
    items: Vec<&'a Item>,
}

fn by_page(b: &Board) -> Vec<Counted<'_>> {
    let mut at: Map<&str, usize> = Map::default();
    let mut out: Vec<Counted> = vec![];
    for p in b.pages() {
        at.insert(&p.id, out.len());
        out.push(Counted { page: p, items: vec![] });
    }
    for i in b.items() {
        if let Some(&n) = at.get(i.page.as_str()) {
            out[n].items.push(i);
        }
    }
    out
}

fn zone_names(b: &Board, page: &str) -> String {
    let mut names: Vec<&str> = vec![];
    for t in b.zones().iter().filter(|z| z.page == page).filter_map(|z| b.find_tag(&z.tag)) {
        if !names.contains(&t.name.as_str()) { names.push(&t.name) }
    }
    if names.is_empty() { return String::new() }
    let more = if names.len() > 12 { format!(" and {} more", names.len() - 12) } else { String::new() };
    format!("; zones: {}{more}", names.iter().take(12).copied().collect::<Vec<_>>().join(", "))
}

/// As many as fit, and how many more there are.
fn listed(all: Vec<String>, most: usize, sep: &str, more: &str) -> String {
    let (mut out, count) = (String::new(), all.len());
    for (n, s) in all.into_iter().enumerate() {
        if out.len() + s.len() > most {
            return format!("{out}{sep}… and {} more: {more}", number(count - n));
        }
        if n > 0 { out += sep }
        out += &s;
    }
    out
}

/// Where the zones of a page are, or those of a tag. Ids only where the tag doesn't say which.
pub fn zones(b: &Board, page: Option<&Page>, tag: Option<&str>) -> String {
    let tag = tag.and_then(|t| b.find_tag(t)).map(|t| t.id.as_str());
    let all: Vec<&Zone> = b.zones().iter().filter(|z| page.is_none_or(|p| z.page == p.id) && tag.is_none_or(|t| z.tag == t)).collect();
    if all.is_empty() || page.is_none() && tag.is_none() { return String::new() }
    let said = all.iter().take(ZONES).map(|z| {
        let on = if page.is_none() { b.find_page(&z.page).map_or(String::new(), |p| format!(" on {}", p.name)) } else { String::new() };
        let id = if all.iter().any(|o| o.id != z.id && o.tag == z.tag && o.page == z.page) { format!(" (id {})", z.id) } else { String::new() };
        format!("{}{on} {:.0},{:.0} {:.0}×{:.0}{id}", b.find_tag(&z.tag).map_or("", |t| &t.name), z.x, z.y, z.w, z.h)
    }).collect::<Vec<_>>().join("; ");
    let more = if all.len() > ZONES { format!("; and {} more", all.len() - ZONES) } else { String::new() };
    format!("Zones: {said}{more}\n")
}

/// `rev`: said if it's wanted, with where the board's files are.
pub fn board(b: &Board, rev: Option<u64>, find: Option<&str>) -> String {
    let like = find.map(str::trim).filter(|f| !f.is_empty()).map(Words::phrase);
    let has = |name: &str| like.as_ref().is_none_or(|w| w.is_in(name));
    let pages = by_page(b);
    let (items, on) = (number(b.items().len()), number(pages.len()));
    let mut s = format!("Board {} \"{}\": {items} items on {on} page{}", b.id(), b.name(), if pages.len() == 1 { "" } else { "s" });
    s += &rev.map_or("\n".to_string(), |r| format!(", revision {r}. Its files are in {}\n", b.root().display()));
    let shown: Vec<&Counted> = pages.iter().filter(|p| has(&p.page.name)).collect();
    if shown.is_empty() {
        s += &format!("No page is called that. Closest: {}\n", nearest(find.unwrap_or_default(), pages.iter().map(|p| p.page.name.as_str()), 8).join(", "));
    } else if shown.len() <= PAGES_IN_DETAIL {
        s += "Pages:\n";
        for p in &shown {
            let what = if p.items.is_empty() { "empty".to_string() } else { kinds(&p.items) };
            s += &format!("- {}: {what}{}\n", p.page.name, zone_names(b, &p.page.id));
        }
    } else {
        let all = shown.iter().map(|p| format!("{} ({})", p.page.name, number(p.items.len()))).collect();
        s += &format!("Pages (with how many items): {}\n", listed(all, PAGES, ", ", "find them by name with `find`"));
    }
    s += &added_to(&pages);
    s += &tags(b, &pages, &has);
    let timelines: Vec<String> = b.items().iter().filter(|i| i.kind == Kind::Timeline && has(&i.caption)).map(|i| b.call(i)).collect();
    if !timelines.is_empty() {
        s += &format!("Timelines: {}\n", listed(timelines, 800, ", ", "get_items with kind timeline"));
    }
    if b.trash().len() > 0 {
        s += &format!("In the trash: {} (get_items with trash: true)\n", number(b.trash().len()));
    }
    s
}

/// Where work went on last.
fn added_to(pages: &[Counted]) -> String {
    let mut last: Vec<((u64, u32), &str)> = pages.iter()
        .filter_map(|p| Some((p.items.iter().map(|i| (i.added, i.n)).max().filter(|l| l.0 > 0)?, p.page.name.as_str()))).collect();
    last.sort_by_key(|l| std::cmp::Reverse(l.0));
    if pages.len() < 2 || last.is_empty() { return String::new() }
    format!("Last added to: {}\n", last.iter().take(3).map(|((t, _), p)| format!("{p} ({})", age(*t))).collect::<Vec<_>>().join(", "))
}

/// How many items have each tag, their own or their zone's.
fn tagged<'a>(b: &'a Board, pages: &[Counted<'a>]) -> Map<&'a str, usize> {
    let mut on: Map<&str, usize> = Map::default();
    for t in b.items().iter().flat_map(|i| &i.tags) {
        *on.entry(t.as_str()).or_default() += 1;
    }
    for p in pages {
        let zones: Vec<&Zone> = b.zones().iter().filter(|z| z.page == p.page.id).collect();
        for i in p.items.iter().filter(|_| !zones.is_empty()) {
            let at = b.middle(i);
            let mut tags: Vec<&str> = zones.iter().filter(|z| z.has(at) && !i.tags.contains(&z.tag)).map(|z| z.tag.as_str()).collect();
            tags.sort_unstable();
            tags.dedup();
            for t in tags { *on.entry(t).or_default() += 1 }
        }
    }
    on
}

fn tags(b: &Board, pages: &[Counted], has: &dyn Fn(&str) -> bool) -> String {
    let on_items = tagged(b, pages);
    let all: Vec<String> = b.tags().iter().filter(|t| has(&t.name)).map(|t| {
        let zones = b.zones().iter().filter(|z| z.tag == t.id).count();
        let mut on = vec![];
        if let Some(n) = on_items.get(t.id.as_str()) { on.push(number(*n)) }
        if zones > 0 { on.push(format!("{zones} zone{}", if zones == 1 { "" } else { "s" })) }
        if t.skip { on.push("skip: left out unless asked for".into()) }
        if on.is_empty() { t.name.clone() } else { format!("{} ({})", t.name, on.join(", ")) }
    }).collect();
    if all.is_empty() { String::new() } else { format!("Tags (on how many items): {}\n", listed(all, TAGS, ", ", "find them by name with `find`")) }
}

/// Every nth, when there are too many.
fn sampled<T>(all: &[T], most: usize) -> (impl Iterator<Item = &T>, usize) {
    let step = all.len().div_ceil(most).max(1);
    (all.iter().step_by(step), step)
}

fn span(items: &[&Item]) -> String {
    let ends = |f: &dyn Fn(&Item) -> f64| items.iter().map(|i| f(i)).fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    let ((x0, x1), (y0, y1)) = (ends(&|i| i.x), ends(&|i| i.y));
    format!("x {x0:.0} to {x1:.0}, y {y0:.0} to {y1:.0}")
}

/// What to ask for instead of all of it.
pub fn page(b: &Board, p: &Page, items: &[&Item]) -> String {
    let mut s = format!("{}: {} ({}), too many to list at once. {}\n", p.name, kinds(items), number(items.len()), span(items));
    let zones: Vec<&Zone> = b.zones().iter().filter(|z| z.page == p.id).collect();
    if !zones.is_empty() {
        let (some, step) = sampled(&zones, ZONES);
        s += &format!("Zones ({}{}), read one with `tag`:\n", number(zones.len()), every(step));
        for z in some {
            let n = items.iter().filter(|i| z.has(b.middle(i))).count();
            s += &format!("- {}: {} items, {:.0},{:.0} {:.0}×{:.0}\n", b.find_tag(&z.tag).map_or("", |t| &t.name), number(n), z.x, z.y, z.w, z.h);
        }
    }
    let heads = b.sections(&p.id);
    if !heads.is_empty() {
        let (some, step) = sampled(&heads, HEADINGS);
        s += &format!("Headings ({}{}), read what's below one with `under`:\n", number(heads.len()), every(step));
        for h in some {
            let n = items.iter().filter(|i| h.has(i)).count();
            s += &format!("- #{} \"{}\" at {:.0},{:.0}: {} items\n", h.heading.n, cut(&h.words.split_whitespace().collect::<Vec<_>>().join(" "), 60),
                h.heading.x, h.heading.y, number(n));
        }
    }
    s + "Ask for the part you need: tag, under, text, kind or within; or `from: 1` for all of it in reading order, part by part."
}

fn every(step: usize) -> String {
    if step > 1 { format!(", one in {step} shown") } else { String::new() }
}
