use super::{Batch, Meant};
use crate::board::{Board, Item, ItemPatch, Kind, Priority, TRASH_DIR, Which, few, pick_deleted};
use crate::error::{Error, Result};
use std::collections::HashSet;

pub struct ItemChange {
    pub text: Option<String>,
    pub caption: Option<String>,
    pub width: Option<f64>,
    pub font_size: Option<f64>,
    pub priority: Option<Priority>,
    pub add_tags: Vec<String>,
    pub remove_tags: Vec<String>,
    pub to_front: bool,
}

impl ItemChange {
    fn says(&self) -> Vec<String> {
        let mut out = vec![];
        if self.text.is_some() { out.push("text".into()) }
        if self.caption.is_some() { out.push("caption".into()) }
        if let Some(w) = self.width { out.push(format!("width {w:.0}")) }
        if let Some(f) = self.font_size { out.push(format!("font size {f:.0}")) }
        if let Some(p) = self.priority { out.push(format!("priority {p:?}").to_lowercase()) }
        out.extend(self.add_tags.iter().map(|t| format!("+{}", t.trim())));
        out.extend(self.remove_tags.iter().map(|t| format!("-{}", t.trim())));
        if self.to_front { out.push("to the front".into()) }
        out
    }
}

impl Board {
    pub(super) fn update_items(&mut self, m: &Meant, c: ItemChange) -> Result<String> {
        let says = c.says();
        if says.is_empty() {
            return Err(Error::invalid("nothing to change: give text, caption, width, font_size, priority, add_tags, remove_tags or to_front"));
        }
        self.check_kinds(m, &c)?;
        let had = self.tags().len();
        let add = c.add_tags.iter().map(|t| Ok(self.add_tag(t, None)?.id)).collect::<Result<Vec<_>>>()?;
        let made: Vec<String> = self.tags()[had..].iter().map(|t| t.name.clone()).collect();
        let remove = c.remove_tags.iter().map(|t| Ok(self.tag_named(t)?.id.clone())).collect::<Result<Vec<_>>>()?;
        let mut still = 0;
        for (z, id) in (self.next_z()..).zip(&m.ids) {
            let i = self.item(id).unwrap();
            let tags = (!add.is_empty() || !remove.is_empty()).then(|| {
                let own = i.tags.iter().filter(|t| !remove.contains(t)).cloned();
                own.chain(add.iter().filter(|t| !i.tags.contains(t)).cloned()).collect::<Vec<_>>()
            });
            if !remove.is_empty() && self.zone_tags(i, &self.kept_text(i)).iter().any(|t| remove.contains(t)) {
                still += 1;
            }
            let patch = ItemPatch {
                text: c.text.clone(), caption: c.caption.clone(), w: c.width, font: c.font_size, priority: c.priority, tags,
                z: c.to_front.then_some(z), ..Default::default()
            };
            self.update(id, patch)?;
        }
        let mut said = format!("{} on {}", says.join(", "), self.done_to(m));
        if c.text.is_some() || c.font_size.is_some() || c.width.is_some() {
            said += &self.size_now(&m.ids);
        }
        if !made.is_empty() {
            said += &format!("; new tag{}: {}", if made.len() == 1 { "" } else { "s" }, made.join(", "));
        }
        if still > 0 {
            said += &format!("; {still} still have it from a zone they're in: move them out of it, or change the zone");
        }
        Ok(said)
    }

    /// What an item doesn't have can't be changed on it.
    fn check_kinds(&self, m: &Meant, c: &ItemChange) -> Result<()> {
        let items = || m.ids.iter().filter_map(|id| self.item(id));
        if c.text.is_some() || c.font_size.is_some() {
            if let Some(i) = items().find(|i| i.kind != Kind::Text) {
                let what = if c.text.is_some() { "text (its words are its `caption`)" } else { "font size" };
                return Err(Error::invalid(format!("{} is {}: it has no {what}", self.call(i), a_kind(i.kind))));
            }
            if c.text.is_some() && m.ids.len() > 1 {
                return Err(Error::invalid(format!("one text for {}? Give each its own edit, or use replace_text", self.list(&m.ids))));
            }
            if c.text.as_ref().is_some_and(|t| t.trim().is_empty()) {
                return Err(Error::invalid("the text is empty: delete the item instead"));
            }
        }
        if c.caption.is_some() && let Some(i) = items().find(|i| i.kind == Kind::Text) {
            return Err(Error::invalid(format!("{} is a text: it has no caption, change its `text`", self.call(i))));
        }
        Ok(())
    }

    pub(super) fn delete_items(&mut self, m: &Meant) -> Result<String> {
        let said = self.done_to(m);
        let used = self.used_in(&m.ids);
        let elsewhere = self.still_on(&m.ids);
        self.delete_all(&m.ids.iter().cloned().collect::<HashSet<_>>())?;
        let mut out = format!("deleted {said}");
        if !elsewhere.is_empty() {
            let more = if elsewhere.len() > 10 { format!(", and {} more", elsewhere.len() - 10) } else { String::new() };
            out += &format!("; still there: {}{more}", elsewhere.iter().take(10).map(String::as_str).collect::<Vec<_>>().join(", "));
        }
        if !used.is_empty() {
            out += &format!("; clips of it are missing now in {}", used.join(", "));
        }
        Ok(out)
    }

    /// Where else these are shown, once they're deleted.
    fn still_on(&self, ids: &[String]) -> Vec<String> {
        let gone: HashSet<&String> = ids.iter().collect();
        ids.iter().filter_map(|id| self.item(id)).filter_map(|i| {
            let on = few(self.others(i).filter(|o| !gone.contains(&o.id)), |o| format!("#{} on {}", o.n, self.find_page(&o.page).map_or("", |p| &p.name)));
            (!on.is_empty()).then(|| format!("{on} (the same as #{})", i.n))
        }).collect()
    }

    /// The timelines that have clips of these, by name.
    fn used_in(&self, ids: &[String]) -> Vec<String> {
        let ids: HashSet<&String> = ids.iter().collect();
        self.items().iter().filter(|i| i.kind == Kind::Timeline && !ids.contains(&i.id)).filter(|t| {
            let clips = crate::board::timeline::parse(&self.kept_text(t)).map(|tl| tl.tracks.into_iter().flat_map(|k| k.clips).collect::<Vec<_>>());
            clips.is_ok_and(|c| c.iter().any(|c| ids.contains(&c.item)))
        }).map(|t| self.call(t)).collect()
    }

    pub(super) fn restore_items(&mut self, which: &Which, expect: Option<usize>, batch: &mut Batch) -> Result<String> {
        which.narrows()?;
        let found: Vec<(Item, String)> = self.in_trash(which)?.into_iter().map(|g| (g.was.clone(), format!("{TRASH_DIR}/{}", g.name))).collect();
        if found.is_empty() {
            return Err(Error::not_found("nothing in the trash matches (get_items with `trash: true` lists what's there)"));
        }
        if let Some(n) = expect.filter(|n| *n != found.len()) {
            return Err(Error::invalid(format!("the trash has {} of them, not {n}", found.len())));
        }
        let mut ids = vec![];
        for (was, name) in found {
            ids.push(self.restore(was, Some(&name))?.id);
        }
        batch.keep(&ids);
        Ok(format!("put back {}", self.list(&ids)))
    }

    /// What's in the trash that's meant, the last deleted first.
    pub fn in_trash(&self, which: &Which) -> Result<Vec<&crate::board::Gone<Item>>> {
        Ok(match which {
            Which::These(keys) => {
                let mut out = vec![];
                for key in keys {
                    let key = key.trim().trim_start_matches('#');
                    let n = key.parse::<u32>().ok();
                    out.push(self.trash().rev().find(|g| g.was.id == key || Some(g.was.n) == n).ok_or_else(|| match self.find_item(key) {
                        Ok(i) => Error::invalid(format!("{} isn't in the trash: it's on the board", self.call(i))),
                        Err(_) => Error::not_found(format!("there's no #{key} in the trash")),
                    })?);
                }
                out
            }
            Which::Pick(p) => pick_deleted(self, p)?,
        })
    }
}

fn a_kind(k: Kind) -> &'static str {
    match k {
        Kind::Image => "an image",
        Kind::Video => "a video",
        Kind::Text => "a text",
        Kind::Audio => "a sound",
        Kind::Timeline => "a timeline",
        Kind::Character => "a character",
    }
}
