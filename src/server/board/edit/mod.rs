//! Edits of the board as assistants make them: a list, made all or none, each naming its items by number or by what they are.

mod items;
mod labels;
mod lay;
mod ops;
mod text;
mod warn;

pub use ops::{Edit, Sort, To, read_edits};

use super::changes::Effect;
use super::trash::Records;
use super::{Board, Changes, Index, Item, Past, Which, pick};
use crate::error::{Error, Result};
use std::{collections::HashSet, fs, sync::Arc};

/// Items shown by name for an edit that says which by what they are.
const NAMED: usize = 6;
/// Numbers listed for one edit.
const NUMBERED: usize = 40;

pub struct Done {
    /// What each edit did, a line each.
    pub did: Vec<String>,
    /// The items each edit made, or laid out.
    pub made: Vec<Vec<String>>,
    pub warnings: Vec<String>,
}

/// How the board was, to go back to if one of the edits can't be made.
struct Saved {
    index: Index,
    gone: Records<Item>,
    changes: Changes,
}

/// What an edit needs to know of the ones before it in its list.
struct Batch<'a> {
    made: Vec<Vec<String>>,
    warnings: Vec<String>,
    past: &'a dyn Fn(u64) -> Result<Arc<Past>>,
}

/// The items an edit is about, by id, and how many it left out for a tag marked `skip`.
struct Meant {
    ids: Vec<String>,
    named: bool,
    left_out: Vec<(String, usize)>,
}

impl Board {
    /// `past`: what an earlier revision changed, to undo it.
    pub fn edit(&mut self, ops: &[Edit], past: &dyn Fn(u64) -> Result<Arc<Past>>) -> Result<Done> {
        self.atomically(|b| {
            let mut batch = Batch { made: vec![], warnings: vec![], past };
            let mut did = vec![];
            for (n, op) in ops.iter().enumerate() {
                batch.made.push(vec![]);
                let line = b.one(op.clone(), &mut batch);
                did.push(line.map_err(|e| {
                    let why = e.msg.trim_end_matches('.');
                    Error::new(e.kind, format!("edit {} ({}): {why}. Nothing was changed.", n + 1, op.name()))
                })?);
            }
            let Batch { made, mut warnings, .. } = batch;
            warnings.extend(b.new_overlaps());
            Ok(Done { did, made, warnings })
        })
    }

    /// If `f` fails, the board and its files are as they were.
    pub fn atomically<T>(&mut self, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        let saved = Saved { index: self.index.clone(), gone: self.trash.gone.clone(), changes: std::mem::take(&mut self.changes) };
        let out = f(self);
        match &out {
            Ok(_) => self.changes.merge(saved.changes),
            Err(_) => self.go_back(saved)?,
        }
        out
    }

    fn one(&mut self, op: Edit, batch: &mut Batch) -> Result<String> {
        match op {
            Edit::AddText { text, texts, above, to, columns, width, font_size, tags } => {
                let texts = text.into_iter().chain(texts.into_iter().flatten()).collect();
                if let Some(over) = above {
                    let m = self.meant(&over, None, batch)?;
                    return self.add_above(lay::Texts { texts, to, columns, width, font_size, tags }, &m, batch);
                }
                self.add_texts(lay::Texts { texts, to, columns, width, font_size, tags }, batch)
            }
            Edit::Update { items, text, caption, width, font_size, priority, add_tags, remove_tags, to_front, expect } => {
                let change = items::ItemChange { text, caption, width, font_size, priority, add_tags, remove_tags, to_front };
                self.update_items(&self.meant(&items, expect, batch)?, change)
            }
            Edit::ReplaceText { items, find, pattern, with, expect } =>
                self.replace_text(&self.meant(&items, expect, batch)?, text::finder(find, pattern, &with)?, &with),
            Edit::Move { items, by, to, expect } => self.move_items(&self.meant(&items, expect, batch)?, by, to, batch),
            Edit::Arrange { items, to, columns, sort, width, expect } =>
                self.arrange(&self.meant(&items, expect, batch)?, lay::Rows { to, columns, sort, width }, batch),
            Edit::Show { items, to, columns, sort, width, expect } =>
                self.show_items(&self.meant(&items, expect, batch)?, lay::Rows { to, columns, sort, width }, batch),
            Edit::Delete { items, expect } => {
                let meant = self.meant(&items, expect, batch)?;
                if expect.is_none() && !meant.named {
                    return Err(Error::invalid(format!("this would delete {}. To go on, say how many with `expect`: {}",
                        self.list(&meant.ids), meant.ids.len())));
                }
                self.delete_items(&meant)
            }
            Edit::Restore { items, expect } => self.restore_items(&items, expect, batch),
            Edit::Dismiss { generation } => {
                self.dismiss_job(&generation)?;
                Ok(format!("took the placeholder of generation {generation} off the board"))
            }
            Edit::Undo { rev } => {
                let undone = self.undo(&*(batch.past)(rev)?)?;
                if undone.back == 0 {
                    let why: Vec<String> = undone.kept.iter().take(8).cloned().collect();
                    return Err(Error::invalid(match why.is_empty() {
                        true => format!("revision {rev} is undone already: everything is as it was before it"),
                        false => format!("nothing of revision {rev} can be taken back: {}", why.join("; ")),
                    }));
                }
                batch.warnings.extend(undone.kept.iter().take(20).map(|k| format!("not undone: {k}")));
                if undone.kept.len() > 20 {
                    batch.warnings.push(format!("not undone: {} more, changed again since", undone.kept.len() - 20));
                }
                let were = if undone.back == 1 { "it was" } else { "they were" };
                Ok(format!("undid revision {rev}: {} put back as {were}", things(undone.back)))
            }
            other => self.change_labels(other, batch),
        }
    }

    fn meant(&self, which: &Which, expect: Option<usize>, batch: &Batch) -> Result<Meant> {
        let meant = match which {
            Which::These(keys) => {
                let mut ids: Vec<String> = vec![];
                for key in keys {
                    match key.trim().strip_prefix('@') {
                        Some(n) => ids.extend(self.made_by(n, batch)?),
                        None => ids.push(self.find_item(key)?.id.clone()),
                    }
                }
                let mut seen = HashSet::new();
                ids.retain(|i| seen.insert(i.clone()));
                Meant { ids, named: true, left_out: vec![] }
            }
            Which::Pick(p) => {
                which.narrows()?;
                let found = pick(self, p)?;
                let mut items = found.items;
                super::reading_order(&mut items);
                let left_out = found.left_out.into_iter().map(|(t, n)| (t.name, n)).collect();
                Meant { ids: items.into_iter().map(|i| i.id.clone()).collect(), named: false, left_out }
            }
        };
        if let Some(n) = expect.filter(|n| *n != meant.ids.len()) {
            return Err(Error::invalid(format!("it's {} now, not {n}: {}", meant.ids.len(), self.list(&meant.ids))));
        }
        if meant.ids.is_empty() {
            return Err(Error::invalid(format!("no item matches{}", meant.skipped())));
        }
        Ok(meant)
    }

    /// `9 videos on Takes (#412 "S07a take 1", …)`
    fn list(&self, ids: &[String]) -> String {
        let items: Vec<&Item> = ids.iter().filter_map(|id| self.item(id)).collect();
        let named: Vec<String> = items.iter().take(NAMED).map(|i| self.call(i)).collect();
        let more = if items.len() > NAMED { format!(", and {} more", items.len() - NAMED) } else { String::new() };
        format!("{} ({}{more})", self.count(&items), named.join(", "))
    }

    /// `9 videos on Takes`, `12 items on 3 pages`
    fn count(&self, items: &[&Item]) -> String {
        let kind = items.first().map(|i| i.kind).filter(|k| items.iter().all(|i| i.kind == *k));
        let word = kind.map_or("item".to_string(), |k| match k { super::Kind::Audio => "sound".into(), k => format!("{k:?}").to_lowercase() });
        let mut pages: Vec<&str> = vec![];
        for i in items {
            if !pages.contains(&i.page.as_str()) { pages.push(&i.page) }
        }
        let on = match pages[..] {
            [] => String::new(),
            [one] => format!(" on {}", self.find_page(one).map_or(one, |p| p.name.as_str())),
            _ => format!(" on {} pages", pages.len()),
        };
        format!("{} {word}{}{on}", items.len(), if items.len() == 1 { "" } else { "s" })
    }

    /// What an edit was done to: by name if it was said by what they are, so that a wrong guess shows.
    fn done_to(&self, m: &Meant) -> String {
        let items: Vec<&Item> = m.ids.iter().filter_map(|id| self.item(id)).collect();
        if m.named { format!("{}: {}", self.count(&items), self.numbers(&m.ids)) } else { format!("{}{}", self.list(&m.ids), m.skipped()) }
    }

    /// How large the one text is that was changed: whether it has more lines now.
    fn size_now(&self, ids: &[String]) -> String {
        match ids { [id] => self.item(id), _ => None }.filter(|i| i.kind == super::Kind::Text)
            .map_or(String::new(), |i| { let r = self.rect(i); format!(", now {:.0}×~{:.0}", i.w, r.y1 - r.y0) })
    }

    /// What's still there of what the `n`th edit made.
    fn made_by(&self, n: &str, batch: &Batch) -> Result<Vec<String>> {
        let at = n.trim().parse::<usize>().ok().filter(|n| *n >= 1 && *n < batch.made.len());
        let made = at.map(|n| &batch.made[n - 1][..])
            .ok_or_else(|| Error::invalid(format!("\"@{n}\" is what an earlier edit of this list made: @1 is the first")))?;
        let there: Vec<String> = made.iter().filter(|id| self.item(id).is_some()).cloned().collect();
        match (made.is_empty(), there.is_empty()) {
            (true, _) => Err(Error::invalid(format!("edit {n} made no items"))),
            (_, true) => Err(Error::invalid(format!("what edit {n} made is deleted by now"))),
            _ => Ok(there),
        }
    }

    fn numbers(&self, ids: &[String]) -> String {
        let all: Vec<String> = ids.iter().filter_map(|id| self.item(id)).take(NUMBERED).map(|i| format!("#{}", i.n)).collect();
        if ids.len() > NUMBERED { format!("{} … ({} in all)", all.join(" "), ids.len()) } else { all.join(" ") }
    }

    fn go_back(&mut self, saved: Saved) -> Result<()> {
        for done in std::mem::take(&mut self.changes.files).into_iter().rev() {
            match done {
                Effect::Made(rel) => { fs::remove_file(self.root.join(&rel))?; self.forget(&rel) }
                Effect::Wrote(rel, old) => { fs::write(self.root.join(&rel), &*old)?; self.forget(&rel) }
                Effect::Trashed(rel, name) => super::move_to(&self.trash.path(&name), &self.root.join(rel))?,
                Effect::TookBack(rel, gone) => { super::move_to(&self.root.join(&rel), &self.trash.path(&gone.name))?; self.forget(&rel) }
            }
        }
        let last_n = self.index.last_n;
        (self.index, self.trash.gone, self.changes) = (saved.index, saved.gone, saved.changes);
        // The refusal may have named what was made: those numbers aren't given again.
        self.changes.numbers |= last_n > self.index.last_n;
        self.index.last_n = last_n;
        self.reindex();
        Ok(())
    }
}

impl Batch<'_> {
    fn keep(&mut self, ids: &[String]) {
        *self.made.last_mut().unwrap() = ids.to_vec();
    }
}

impl Meant {
    fn skipped(&self) -> String {
        if self.left_out.is_empty() { return String::new() }
        let all: Vec<String> = self.left_out.iter().map(|(t, n)| format!("{n} tagged {t}")).collect();
        format!(" (left out, as their tag is marked skip: {}; `all: true` takes them too)", all.join(", "))
    }
}

fn things(n: usize) -> String {
    format!("{n} thing{}", if n == 1 { "" } else { "s" })
}
