use super::Meant;
use crate::board::{Board, ItemPatch, Kind, Pattern};
use crate::error::{Error, Result};
use regex::Regex;
use std::collections::HashSet;

pub enum Finder {
    /// As it's written.
    Phrase(String),
    Pattern(Pattern, String),
}

/// `$1b` is group 1 and then a b, though to the regex it's a group called `1b`, which would leave nothing there.
fn groups_in(with: &str, pattern: &Pattern) -> Result<String> {
    let group = Regex::new(r"\$(?:\$|(\d+)|\{(\w+)\}|([A-Za-z_]\w*))").unwrap();
    let there = pattern.groups();
    let (mut out, mut from) = (String::new(), 0);
    for c in group.captures_iter(with) {
        let whole = c.get(0).unwrap();
        out += &with[from..whole.start()];
        from = whole.end();
        match (1..4).find_map(|n| c.get(n)).map(|m| m.as_str()) {
            None => out += "$$",
            Some(name) if there.iter().any(|t| t == name) => out += &format!("${{{name}}}"),
            Some(name) => return Err(Error::invalid(format!(
                "`with` says ${name}, and the pattern has {}: write $$ for a plain dollar", match there.len() {
                    1 => "no groups (put what's to be kept in brackets)".to_string(),
                    _ => format!("the groups {}", there[1..].iter().map(|t| format!("${t}")).collect::<Vec<_>>().join(", ")),
                }))),
        }
    }
    Ok(out + &with[from..])
}

pub fn finder(find: Option<String>, pattern: Option<String>, with: &str) -> Result<Finder> {
    match (find, pattern) {
        (Some(f), None) if !f.is_empty() => Ok(Finder::Phrase(f)),
        (None, Some(p)) => {
            let p = Pattern::new(&p, false)?;
            let with = groups_in(with, &p)?;
            Ok(Finder::Pattern(p, with))
        }
        _ => Err(Error::invalid("say what to replace: `find` (a phrase, as it's written) or `pattern` (a regular expression)")),
    }
}

impl Finder {
    fn count(&self, text: &str) -> Result<usize> {
        match self {
            Finder::Phrase(f) => Ok(text.matches(f.as_str()).count()),
            Finder::Pattern(p, _) => p.count(text),
        }
    }

    fn replace(&self, text: &str, with: &str) -> Result<String> {
        match self {
            Finder::Phrase(f) => Ok(text.replace(f.as_str(), with)),
            Finder::Pattern(p, with) => p.replace(text, with),
        }
    }
}

impl Board {
    pub(super) fn replace_text(&mut self, m: &Meant, finder: Finder, with: &str) -> Result<String> {
        // What's shown on several pages has one text: it's changed once.
        let (mut files, mut times, mut changed) = (HashSet::new(), 0, vec![]);
        for id in &m.ids {
            let i = self.item(id).unwrap().clone();
            if !files.insert(i.file.clone()) {
                continue;
            }
            let was = if i.kind == Kind::Text { self.read_text(&i) } else { i.caption.as_str().into() };
            let found = finder.count(&was)?;
            if found == 0 {
                continue;
            }
            let new = finder.replace(&was, with)?;
            if i.kind == Kind::Text && new.trim().is_empty() {
                return Err(Error::invalid(format!("that would leave {} without any text: delete it instead", self.call(&i))));
            }
            let (text, caption) = if i.kind == Kind::Text { (Some(new), None) } else { (None, Some(new)) };
            let patch = ItemPatch { text, caption, ..Default::default() };
            self.update(id, patch)?;
            times += found;
            changed.push(id.clone());
        }
        if changed.is_empty() {
            return Err(Error::invalid(self.nothing_found(m, &finder)));
        }
        let done = Meant { ids: changed, named: false, left_out: m.left_out.clone() };
        let rest = files.len() - done.ids.len();
        let without = if rest > 0 { format!("; {rest} didn't have it") } else { String::new() };
        let size = self.size_now(&done.ids);
        Ok(format!("replaced {times} time{} in {}{size}{without}", if times == 1 { "" } else { "s" }, self.done_to(&done)))
    }

    fn nothing_found(&self, m: &Meant, finder: &Finder) -> String {
        let what = match finder { Finder::Phrase(f) => format!("\"{f}\""), Finder::Pattern(p, _) => format!("`{}`", p.as_str()) };
        let loose = match finder {
            Finder::Phrase(f) => {
                let words = crate::board::Words::phrase(f);
                m.ids.iter().filter_map(|id| self.item(id)).find_map(|i| {
                    let said = self.words_of(i);
                    words.find(&said).map(|(a, b)| format!(": {} has \"{}\"", self.call(i), &said[a..b]))
                })
            }
            Finder::Pattern(..) => None,
        };
        format!("{what} isn't in {} as it's written{}", if m.ids.len() == 1 { "it" } else { "any of them" }, loose.unwrap_or_default())
    }
}
