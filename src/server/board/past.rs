//! What a change to the board changed: to say it, and to take it back.

use super::{Board, Changes, Item, ItemPatch, Kind, Labels, State, timeline::item_name};
use crate::error::Result;
use std::collections::{HashMap, HashSet};

/// An item that was added (no `before`), removed (no `after`) or changed.
#[derive(Clone, Debug)]
pub struct Changed {
    pub id: String,
    pub before: Option<State>,
    pub after: Option<State>,
}

#[derive(Clone, Debug, Default)]
pub struct Past {
    pub items: Vec<Changed>,
    /// Before and after.
    pub labels: Option<(Labels, Labels)>,
    /// Texts another program changed in the folder.
    pub outside: Vec<String>,
}

#[derive(Default, Debug)]
pub struct Undone {
    pub back: usize,
    /// What was left as it is, and why.
    pub kept: Vec<String>,
}

impl Past {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.labels.is_none() && self.outside.is_empty()
    }

    /// About how many bytes it takes.
    pub fn size(&self) -> usize {
        let of = |s: &Option<State>| s.as_ref().map_or(0, |s| 1000 + s.text.as_ref().map_or(0, |t| t.len()));
        let labels = |l: &Labels| 200 * (l.tags.len() + l.zones.len() + l.pages.len());
        let items: usize = self.items.iter().map(|c| of(&c.before) + of(&c.after)).sum();
        items + 100 * self.outside.len() + self.labels.as_ref().map_or(0, |(was, now)| labels(was) + labels(now))
    }

    /// To be made before anything else changes.
    pub fn of(b: &Board, c: &Changes) -> Past {
        let items = c.was.iter().filter_map(|(id, before)| {
            let now = b.item(id);
            let rewritten = before.as_ref().is_none_or(|s| s.text.is_some());
            let after = now.map(|i| State {
                item: Item { frames: None, wave: None, generation: None, ..i.clone() },
                text: (rewritten && i.kind.is_words()).then(|| b.kept_text(i)),
            });
            let same = match (before, &after) {
                (None, None) => true,
                (Some(x), Some(y)) => x.text == y.text && placed(&x.item) == placed(&y.item) && shared(&x.item) == shared(&y.item),
                _ => false,
            };
            (!same).then(|| Changed { id: id.clone(), before: before.clone(), after })
        }).collect();
        let labels = c.labels.clone().map(|was| (was, b.labels())).filter(|(was, now)| was != now);
        Past { items, labels, outside: c.outside.clone() }
    }
}

fn placed(i: &Item) -> (&str, [f64; 3], i64, Option<f64>) {
    (&i.page, [i.x, i.y, i.w], i.z, i.font)
}

fn shared(i: &Item) -> (&str, super::Priority, &[String]) {
    (&i.caption, i.priority, &i.tags)
}

/// What an item is called, in a line about it.
pub fn called(i: &Item, text: Option<&str>) -> String {
    let words = match (i.kind, text) {
        (Kind::Text, Some(t)) => t.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => item_name(i),
    };
    let short: String = words.chars().take(48).collect();
    format!("#{} \"{}{}\"", i.n, short.trim_end(), if short.len() < words.len() { "…" } else { "" })
}

impl Board {
    pub fn call(&self, i: &Item) -> String {
        called(i, (i.kind == Kind::Text).then(|| self.kept_text(i)).as_deref())
    }

    /// Takes a change back, but for what was changed again since: that's kept as it is now.
    pub fn undo(&mut self, past: &Past) -> Result<Undone> {
        let mut out = Undone::default();
        // Before anything is put back: what was added may be one more place of something that was changed too.
        let mut added = HashSet::new();
        for (c, after) in past.items.iter().filter(|c| c.before.is_none()).filter_map(|c| Some((c, c.after.as_ref()?))) {
            let Some(now) = self.item(&c.id) else { continue };
            let text = after.text.as_ref().map(|_| self.kept_text(now));
            if shared(now) != shared(&after.item) || text != after.text {
                out.kept.push(format!("{} (changed since it was added)", self.call(now)));
                continue;
            }
            added.insert(c.id.clone());
        }
        if let Some((before, after)) = &past.labels {
            self.labels_back(before, after, &mut out);
        }
        let gone: Vec<&State> = past.items.iter().filter(|c| c.after.is_none()).filter_map(|c| c.before.as_ref()).collect();
        self.put_back(&gone, &mut out);
        out.back += self.delete_all(&added)?.len();
        for c in &past.items {
            if let (Some(before), Some(after)) = (&c.before, &c.after) {
                self.change_back(before, after, &mut out)?;
            }
        }
        self.as_they_were(&gone)?;
        out.kept.extend(past.outside.iter().map(|f| format!("what another program wrote in {f}")));
        if let Some((before, after)) = &past.labels {
            self.labels_gone(before, after, &mut out);
        }
        Ok(out)
    }

    fn put_back(&mut self, gone: &[&State], out: &mut Undone) {
        // The one whose file is in the trash first: its other places need the file.
        let names: HashMap<&str, &str> = self.trash.all().rev().map(|g| (g.was.id.as_str(), g.name.as_str())).collect();
        let mut order: Vec<(&&State, Option<String>)> = gone.iter().map(|s| (s, names.get(s.item.id.as_str()).map(|n| n.to_string()))).collect();
        order.sort_by_key(|(_, name)| name.is_none());
        for (s, name) in order {
            // As it was before the change, which may have altered it first; a `State` leaves the large parts out.
            let was = name.as_ref().and_then(|n| self.trash.get(n)).map_or_else(|| s.item.clone(), |g| {
                let g = g.was.clone();
                Item { file: g.file, frames: g.frames, wave: g.wave, generation: g.generation, poster: g.poster, ..s.item.clone() }
            });
            match self.restore(was, name.map(|n| format!("{}/{n}", super::TRASH_DIR)).as_deref()) {
                Ok(_) => out.back += 1,
                Err(e) => out.kept.push(format!("{} (it can't be put back: {})", called(&s.item, s.text.as_deref()), e.msg)),
            }
        }
    }

    /// Words and tags of what was put back, which the change may have altered before it was deleted. Something
    /// that's shown elsewhere too has them from there.
    fn as_they_were(&mut self, back: &[&State]) -> Result<()> {
        let ids: HashSet<&str> = back.iter().map(|s| s.item.id.as_str()).collect();
        for s in back {
            let Some(now) = self.item(&s.item.id).cloned() else { continue };
            if self.others(&now).any(|o| !ids.contains(o.id.as_str())) { continue }
            if shared(&now) != shared(&s.item) {
                let (caption, priority, tags) = (Some(s.item.caption.clone()), Some(s.item.priority), Some(s.item.tags.clone()));
                self.update(&now.id, ItemPatch { caption, priority, tags, ..Default::default() })?;
            }
            if let Some(t) = s.text.as_ref().filter(|t| now.kind == Kind::Text && self.kept_text(&now) != **t) {
                self.rewrite(&now, t)?;
            }
        }
        Ok(())
    }

    fn change_back(&mut self, before: &State, after: &State, out: &mut Undone) -> Result<()> {
        let Some(now) = self.item(&after.item.id).cloned() else {
            out.kept.push(format!("{} (deleted since)", called(&after.item, after.text.as_deref())));
            return Ok(());
        };
        let text = after.text.as_ref().map(|_| self.kept_text(&now));
        let (a, b, n) = (&after.item, &before.item, &now);
        let mut again = vec![];
        // `None` where nothing is to be done; what isn't as it was left is named.
        let mut back = |what: &'static str, was: bool, left: bool| {
            if !was && !left { again.push(what) }
            !was && left
        };
        let (at_a, at_b, at_n) = ((a.x, a.y, &a.page), (b.x, b.y, &b.page), (n.x, n.y, &n.page));
        let place = at_a != at_b && back("its place", at_b == at_n, at_a == at_n);
        let page = b.page != a.page && self.find_page(&b.page).is_some();
        let patch = ItemPatch {
            x: place.then_some(b.x), y: place.then_some(b.y), page: (place && page).then(|| b.page.clone()),
            w: (a.w != b.w && back("its width", b.w == n.w, a.w == n.w)).then_some(b.w),
            z: (a.z != b.z && a.z == n.z).then_some(b.z),
            font: (a.font != b.font && back("its font size", b.font == n.font, a.font == n.font)).then_some(b.font.unwrap_or(0.0)),
            caption: (a.caption != b.caption && back("its caption", b.caption == n.caption, a.caption == n.caption)).then(|| b.caption.clone()),
            priority: (a.priority != b.priority && back("its priority", b.priority == n.priority, a.priority == n.priority)).then_some(b.priority),
            tags: (a.tags != b.tags && back("its tags", b.tags == n.tags, a.tags == n.tags)).then(|| b.tags.clone()),
            text: None,
            zone: None,
        };
        let words = match (&before.text, &after.text) {
            (Some(b), Some(a)) if a != b && now.kind == Kind::Timeline => {
                out.kept.push(format!("the edits of {} (edit_timeline with `revert_to` takes them back)", self.call(&now)));
                None
            }
            (Some(b), Some(a)) if a != b => {
                let what = if now.kind == Kind::Text { "its text" } else { "what it is made of" };
                back(what, Some(b) == text.as_ref(), Some(a) == text.as_ref()).then_some(b)
            }
            _ => None,
        };
        let mut done = Ok(());
        if let Some(words) = words {
            done = self.rewrite(&now, words).map(|_| self.changed(&now.id));
        }
        if done.is_ok() && patch != ItemPatch::default() {
            done = self.update(&now.id, patch.clone()).map(|_| ());
        }
        match done {
            Ok(()) if words.is_some() || patch != ItemPatch::default() => out.back += 1,
            Ok(()) => {}
            Err(e) => out.kept.push(format!("{} ({})", self.call(&now), e.msg)),
        }
        if !again.is_empty() {
            out.kept.push(format!("{} of {} (changed again since)", again.join(" and "), self.call(&now)));
        }
        Ok(())
    }

    /// Pages, tags and zones that were removed or changed.
    fn labels_back(&mut self, before: &Labels, after: &Labels, out: &mut Undone) {
        let mut any = false;
        // What the change added gives its name back.
        let added = |id: &str| after.pages.iter().any(|x| x.id == id) && !before.pages.iter().any(|x| x.id == id)
            || after.tags.iter().any(|x| x.id == id) && !before.tags.iter().any(|x| x.id == id);
        for (at, p) in before.pages.iter().enumerate() {
            let (now, left) = (self.index.pages.iter().position(|x| x.id == p.id), after.pages.iter().find(|x| x.id == p.id));
            let taken = self.index.pages.iter().any(|x| x.id != p.id && x.name.eq_ignore_ascii_case(&p.name) && !added(&x.id));
            match (now, left) {
                _ if taken && left != Some(p) => out.kept.push(format!("the page \"{}\" (there's another by that name now)", p.name)),
                (None, None) => { self.index.pages.insert(at.min(self.index.pages.len()), p.clone()); any = true }
                (Some(n), Some(l)) if l != p && self.index.pages[n] == *l => { self.index.pages[n] = p.clone(); any = true }
                _ => {}
            }
        }
        for t in &before.tags {
            let (now, left) = (self.index.tags.iter().position(|x| x.id == t.id), after.tags.iter().find(|x| x.id == t.id));
            let taken = self.index.tags.iter().any(|x| x.id != t.id && x.name.eq_ignore_ascii_case(&t.name) && !added(&x.id));
            match (now, left) {
                _ if taken && left != Some(t) => out.kept.push(format!("the tag \"{}\" (there's another by that name now)", t.name)),
                (None, None) => { self.index.tags.push(t.clone()); any = true }
                (Some(n), Some(l)) if l != t && self.index.tags[n] == *l => { self.index.tags[n] = t.clone(); any = true }
                _ => {}
            }
        }
        for z in &before.zones {
            let (now, left) = (self.index.zones.iter().position(|x| x.id == z.id), after.zones.iter().find(|x| x.id == z.id));
            let there = self.find_page(&z.page).is_some() && self.index.tags.iter().any(|t| t.id == z.tag);
            let changed = match (now, left) {
                (None, None) if there => { self.index.zones.push(z.clone()); true }
                (Some(n), Some(l)) if l != z && self.index.zones[n] == *l && there => { self.changed_in(&l.clone()); self.index.zones[n] = z.clone(); true }
                _ => false,
            };
            if changed {
                self.changed_in(z);
                any = true;
            }
        }
        if any {
            out.back += 1;
            self.changed_board();
        }
    }

    /// Those that were added, unless they're in use by now.
    fn labels_gone(&mut self, before: &Labels, after: &Labels, out: &mut Undone) {
        for z in after.zones.iter().filter(|z| !before.zones.iter().any(|x| x.id == z.id)) {
            if self.index.zones.contains(z) && self.delete_zone(&z.id).is_ok() {
                out.back += 1;
            }
        }
        for p in after.pages.iter().filter(|p| !before.pages.iter().any(|x| x.id == p.id)) {
            if self.index.items.iter().any(|i| i.page == p.id) || self.index.zones.iter().any(|z| z.page == p.id) {
                out.kept.push(format!("the page \"{}\" (there's something on it)", p.name));
            } else if self.index.pages.contains(p) && self.delete_page(&p.id).is_ok() {
                out.back += 1;
            }
        }
        for t in after.tags.iter().filter(|t| !before.tags.iter().any(|x| x.id == t.id)) {
            let used = self.index.items.iter().any(|i| i.tags.contains(&t.id)) || self.index.zones.iter().any(|z| z.tag == t.id);
            if !used && self.index.tags.contains(t) && self.delete_tag(&t.id).is_ok() {
                out.back += 1;
            }
        }
        self.names_apart(before);
        let place = |id: &str| before.pages.iter().position(|p| p.id == id).unwrap_or(usize::MAX);
        self.index.pages.sort_by_key(|p| place(&p.id));
    }

    /// Something added that stays, though its name was given back to what had it before, gets another.
    fn names_apart(&mut self, before: &Labels) {
        let another = |name: &str, all: &[String]| (2..).map(|n| format!("{name} {n}")).find(|n| !all.iter().any(|a| a.eq_ignore_ascii_case(n))).unwrap();
        let (pages, tags): (Vec<String>, Vec<String>) =
            (self.index.pages.iter().map(|p| p.name.clone()).collect(), self.index.tags.iter().map(|t| t.name.clone()).collect());
        let twice = |name: &str, all: &[String]| all.iter().filter(|a| a.eq_ignore_ascii_case(name)).count() > 1;
        for p in self.index.pages.iter_mut().filter(|p| twice(&p.name, &pages) && !before.pages.iter().any(|x| x.id == p.id)) {
            p.name = another(&p.name, &pages);
        }
        for t in self.index.tags.iter_mut().filter(|t| twice(&t.name, &tags) && !before.tags.iter().any(|x| x.id == t.id)) {
            t.name = another(&t.name, &tags);
        }
    }
}
