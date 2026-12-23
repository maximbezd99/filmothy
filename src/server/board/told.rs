//! What changed on the board, in words.

use super::past::called;
use super::{Board, Changed, Item, Kind, Labels, Past, Tag};
use std::collections::{BTreeMap, BTreeSet};

/// This many alike are said one by one; more, together.
const ALONE: usize = 6;
/// Of those said together, this many by number.
const NUMBERED: usize = 30;

impl Past {
    /// Several in a row as one: an item as it was before the first, and after the last.
    pub fn joined<'a>(all: impl Iterator<Item = &'a Past>) -> Past {
        let mut items: BTreeMap<String, Changed> = BTreeMap::new();
        let (mut labels, mut outside): (Option<(Labels, Labels)>, BTreeSet<String>) = (None, BTreeSet::new());
        for p in all {
            for c in &p.items {
                match items.get_mut(&c.id) {
                    Some(first) => {
                        // Only the first change of a text knows what it said before.
                        if let (Some(b), Some(t)) = (&mut first.before, c.before.as_ref().and_then(|b| b.text.clone())) {
                            b.text.get_or_insert(t);
                        }
                        let text = first.after.as_ref().and_then(|a| a.text.clone());
                        first.after = c.after.clone();
                        if let Some(a) = &mut first.after && a.text.is_none() { a.text = text }
                    }
                    None => { items.insert(c.id.clone(), c.clone()); }
                }
            }
            if let Some((before, after)) = &p.labels {
                labels = Some((labels.map_or_else(|| before.clone(), |l| l.0), after.clone()));
            }
            outside.extend(p.outside.iter().cloned());
        }
        Past { items: items.into_values().filter(|c| c.before.is_some() || c.after.is_some()).collect(), labels, outside: outside.into_iter().collect() }
    }

    /// What it changed, a line each: many alike in one line.
    pub fn lines(&self, b: &Board) -> Vec<String> {
        let mut out = vec![];
        if let Some((before, after)) = &self.labels {
            labels(b, before, after, &mut out);
        }
        let mut did: BTreeMap<&str, Vec<Line>> = BTreeMap::new();
        for l in self.items.iter().filter_map(|c| line(b, c)) {
            did.entry(l.verb).or_default().push(l);
        }
        for (verb, all) in did {
            let mut pages: Vec<&Option<String>> = vec![];
            for l in &all {
                if pages.len() <= ALONE && !pages.contains(&&l.page) { pages.push(&l.page) }
            }
            if pages.len() > ALONE {
                out.push(together(verb, " on many pages", &all.iter().collect::<Vec<_>>()));
                continue;
            }
            for page in pages {
                let some: Vec<&Line> = all.iter().filter(|l| l.page == *page).collect();
                let on = page.as_ref().map_or(String::new(), |p| format!(" {p}"));
                if some.len() > ALONE {
                    out.push(together(verb, &on, &some));
                } else {
                    out.extend(some.iter().map(|l| format!("{verb}{on} {}{}", l.who, l.more)));
                }
            }
        }
        if self.outside.len() > ALONE {
            out.push(format!("rewrote {} texts in the board's folder", self.outside.len()));
            return out;
        }
        for f in &self.outside {
            if let Some(i) = b.places(f).next() {
                out.push(format!("rewrote {} in the board's folder", b.call(i)));
            }
        }
        out
    }
}

struct Line {
    verb: &'static str,
    /// `to Selects`, for what was added or deleted.
    page: Option<String>,
    who: String,
    more: String,
}

fn together(verb: &str, on: &str, all: &[&Line]) -> String {
    let some: Vec<&str> = all.iter().take(3).map(|l| l.who.as_str()).collect();
    let numbers: Vec<&str> = all[3..].iter().take(NUMBERED).filter_map(|l| l.who.split(' ').next()).collect();
    let more = all.len() - 3 - numbers.len();
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    format!("{verb}{on} {} items: {}, {}{more}", all.len(), some.join(", "), numbers.join(" "))
}

fn line(b: &Board, c: &Changed) -> Option<Line> {
    let page = |id: &str| b.find_page(id).map_or("a page that's gone".to_string(), |p| p.name.clone());
    let (was, now) = match (&c.before, &c.after) {
        (None, Some(a)) => {
            let i = &a.item;
            let what = format!(" ({:?}) at {:.0},{:.0}", i.kind, i.x, i.y).to_lowercase();
            return Some(Line { verb: "added", page: Some(format!("to {}", page(&i.page))), who: called(i, a.text.as_deref()), more: what });
        }
        (Some(w), None) => {
            let (page, who) = (Some(format!("from {}", page(&w.item.page))), called(&w.item, w.text.as_deref()));
            return Some(Line { verb: "deleted", page, who, more: String::new() });
        }
        (Some(w), Some(a)) => (w, a),
        (None, None) => return None,
    };
    let (w, a) = (&was.item, &now.item);
    let mut did: Vec<(&'static str, String)> = vec![];
    if w.page != a.page {
        did.push(("moved", format!("from {} to {} {:.0},{:.0}", page(&w.page), page(&a.page), a.x, a.y)));
    } else if (w.x, w.y) != (a.x, a.y) {
        did.push(("moved", format!("on {} from {:.0},{:.0} to {:.0},{:.0}", page(&a.page), w.x, w.y, a.x, a.y)));
    }
    if w.w != a.w { did.push(("resized", format!("from {:.0} to {:.0} px wide", w.w, a.w))) }
    if w.font != a.font { did.push(("changed the font size of", format!("to {:.0}", a.font.unwrap_or(28.0)))) }
    if w.caption != a.caption { did.push(("renamed", format!("(was \"{}\")", w.caption))) }
    if w.priority != a.priority { did.push(("changed", format!("to priority {:?}", a.priority).to_lowercase())) }
    if w.tags != a.tags { did.push(("changed the tags of", tag_changes(b.tags(), w, a))) }
    if was.text != now.text {
        did.push(match a.kind {
            Kind::Text => ("rewrote", String::new()),
            _ => ("edited", String::new()),
        });
    }
    if w.z != a.z && did.is_empty() { did.push(("changed what lies on top:", String::new())) }
    let who = if a.kind == Kind::Text { b.item(&a.id).map_or_else(|| called(a, now.text.as_deref()), |i| b.call(i)) } else { called(a, None) };
    let first = did.first()?.0;
    let rest = did.iter().enumerate().map(|(n, (verb, more))| if n == 0 { more.clone() } else { format!("{verb} it {more}") });
    let more = rest.map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect::<Vec<_>>().join(", and ");
    Some(Line { verb: first, page: None, who, more: if more.is_empty() { more } else { format!(" {more}") } })
}

fn tag_changes(tags: &[Tag], w: &Item, a: &Item) -> String {
    let name = |id: &String| tags.iter().find(|t| t.id == *id).map_or("a deleted tag".to_string(), |t| t.name.clone());
    let added = a.tags.iter().filter(|t| !w.tags.contains(t)).map(|t| format!("+{}", name(t)));
    let gone = w.tags.iter().filter(|t| !a.tags.contains(t)).map(|t| format!("-{}", name(t)));
    format!("({})", added.chain(gone).collect::<Vec<_>>().join(" "))
}

fn labels(b: &Board, before: &Labels, after: &Labels, out: &mut Vec<String>) {
    let mut say = |what: &str, was: Vec<(&str, &str)>, now: Vec<(&str, &str)>| {
        out.extend(now.iter().filter(|n| !was.iter().any(|w| w.0 == n.0)).map(|n| format!("added the {what} {}", n.1)));
        out.extend(was.iter().filter(|w| !now.iter().any(|n| w.0 == n.0)).map(|w| format!("deleted the {what} {}", w.1)));
        for w in &was {
            if let Some(n) = now.iter().find(|n| n.0 == w.0 && n.1 != w.1) {
                out.push(format!("renamed the {what} {} to {}", w.1, n.1));
            }
        }
    };
    say("page", before.pages.iter().map(|p| (&*p.id, &*p.name)).collect(), after.pages.iter().map(|p| (&*p.id, &*p.name)).collect());
    say("tag", before.tags.iter().map(|t| (&*t.id, &*t.name)).collect(), after.tags.iter().map(|t| (&*t.id, &*t.name)).collect());
    for t in &after.tags {
        if before.tags.iter().any(|w| w.id == t.id && w.skip != t.skip) {
            out.push(format!("marked the tag {} {}", t.name, if t.skip { "skip" } else { "not skip" }));
        }
    }
    for z in &after.zones {
        match before.zones.iter().find(|w| w.id == z.id) {
            None => out.push(format!("added {}", b.zone_said(z))),
            Some(w) if w != z => out.push(format!("changed {}", b.zone_said(z))),
            _ => {}
        }
    }
    for z in before.zones.iter().filter(|z| !after.zones.iter().any(|a| a.id == z.id)) {
        let tag = before.tags.iter().find(|t| t.id == z.tag).map_or("", |t| &t.name);
        out.push(format!("deleted the zone {tag}"));
    }
}
