//! Items as lines: about a third of what they'd take as JSON, and read as well.

use crate::board::{Board, Item, Kind, Map, Zone, age, few};
use std::{cell::RefCell, fmt::Write};

/// Of a text or a caption, unless the whole of it is asked for.
pub const TEXT: usize = 160;

pub fn cut(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", s[..i].trim_end()),
        None => s.to_string(),
    }
}

/// In quotes, on one line.
pub fn quoted(s: &str, max: usize) -> String {
    let all = s.trim();
    let left = all.chars().count().saturating_sub(max);
    let quoted = |s: &str| serde_json::to_string(s).expect("a string can be written");
    match all.char_indices().nth(max) {
        Some((i, _)) if left > 12 => format!("{} (+{})", quoted(&format!("{}…", all[..i].trim_end())), number(left)),
        _ => quoted(all),
    }
}

/// Seconds, no longer than they need be.
pub fn secs(t: f64) -> String {
    ((t * 100.0).round() / 100.0).to_string()
}

pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Image => "image",
        Kind::Video => "video",
        Kind::Text => "text",
        Kind::Audio => "sound",
        Kind::Timeline => "timeline",
        Kind::Character => "character",
    }
}

/// `420 videos, 1 text`
pub fn kinds(items: &[&Item]) -> String {
    let all = [Kind::Image, Kind::Video, Kind::Text, Kind::Audio, Kind::Timeline, Kind::Character];
    let of = |k: Kind| items.iter().filter(|i| i.kind == k).count();
    let said: Vec<String> = all.into_iter().map(|k| (k, of(k))).filter(|(_, n)| *n > 0)
        .map(|(k, n)| format!("{} {}{}", number(n), kind_name(k), if n == 1 { "" } else { "s" })).collect();
    said.join(", ")
}

pub struct Lines<'a> {
    b: &'a Board,
    zones: Map<&'a str, Vec<&'a Zone>>,
    /// Not said on each line, but once.
    pub usual_font: f64,
    but_tag: Option<&'a str>,
    page: bool,
    text: usize,
    /// The files of the texts said whole.
    read: RefCell<Vec<&'a str>>,
}

impl<'a> Lines<'a> {
    /// `page`: say it on each line.
    pub fn new(b: &'a Board, items: &[&Item], page: bool) -> Lines<'a> {
        let mut sizes: Map<i64, usize> = Map::default();
        for i in items.iter().filter(|i| i.kind == Kind::Text) {
            *sizes.entry(font(i).round() as i64).or_default() += 1;
        }
        let usual_font = sizes.into_iter().max_by_key(|(f, n)| (*n, -f)).map_or(28.0, |(f, _)| f as f64);
        let mut zones: Map<&str, Vec<&Zone>> = Map::default();
        for z in b.zones() {
            zones.entry(z.page.as_str()).or_default().push(z);
        }
        Lines { b, zones, usual_font, but_tag: None, page, text: TEXT, read: RefCell::default() }
    }

    /// The tag they were chosen by is said once, at the top.
    pub fn without_tag(mut self, tag: Option<&str>) -> Lines<'a> {
        self.but_tag = tag.and_then(|t| self.b.find_tag(t)).map(|t| t.id.as_str());
        self
    }

    pub fn whole_texts(mut self) -> Lines<'a> {
        self.text = usize::MAX - 1;
        self
    }

    pub fn read(self) -> Vec<&'a str> {
        self.read.into_inner()
    }

    fn tag_names(&self, ids: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        let mut out = vec![];
        for id in ids.filter(|id| Some(*id) != self.but_tag) {
            if let Some(t) = self.b.find_tag(id) && !out.contains(&t.name.as_str()) {
                out.push(&t.name);
            }
        }
        out
    }

    /// `[its own] {from zones}`
    fn tags(&self, i: &'a Item) -> String {
        let own = self.tag_names(i.tags.iter().map(String::as_str));
        let middle = self.b.middle(i);
        let zones = self.zones.get(i.page.as_str()).into_iter().flatten().filter(|z| z.has(middle));
        let zone = self.tag_names(zones.map(|z| z.tag.as_str()));
        let mut out = String::new();
        if !own.is_empty() { let _ = write!(out, " [{}]", own.join(", ")); }
        if !zone.is_empty() { let _ = write!(out, " {{{}}}", zone.join(", ")); }
        out
    }

    fn also_on(&self, i: &'a Item) -> String {
        few(self.b.others(i), |o| format!("{} #{}", self.page_name(&o.page), o.n))
    }

    pub fn page_name(&self, id: &'a str) -> &'a str {
        self.b.find_page(id).map_or(id, |p| &p.name)
    }

    /// `#412 video 440,4290 400×225 "S07a take 2" [VFX] {Mess} 4s generated`
    pub fn row(&self, i: &'a Item) -> String {
        let r = self.b.rect(i);
        let about = if matches!(i.kind, Kind::Text | Kind::Timeline) { "~" } else { "" };
        let mut s = format!("#{} {}", i.n, kind_name(i.kind));
        if self.page { let _ = write!(s, " on {}", self.page_name(&i.page)); }
        let _ = write!(s, " {:.0},{:.0} {:.0}×{about}{:.0}", i.x, i.y, i.w, r.y1 - r.y0);
        if i.kind == Kind::Text && (font(i) - self.usual_font).abs() >= 0.5 {
            let _ = write!(s, " {:.0}px", font(i));
        }
        let said = self.b.words_of(i);
        if !said.trim().is_empty() {
            let said = quoted(&said, self.text);
            if said.ends_with('"') { self.read.borrow_mut().push(&i.file) }
            let _ = write!(s, " {said}");
        }
        s += &self.tags(i);
        if let Some(t) = i.seconds { let _ = write!(s, " {}s", (t * 10.0).round() / 10.0); }
        if i.generation.is_some() { s += " generated"; }
        if i.priority == crate::board::Priority::Disabled { s += " disabled"; }
        let also = self.also_on(i);
        if !also.is_empty() { let _ = write!(s, " (also on {also})"); }
        s
    }

    /// Everything about one item.
    pub fn whole(&self, i: &'a Item) -> String {
        let r = self.b.rect(i);
        let about = if matches!(i.kind, Kind::Text | Kind::Timeline) { "~" } else { "" };
        let mut s = format!("#{} {} on {}: {:.0},{:.0} {:.0}×{about}{:.0}, z {}", i.n, kind_name(i.kind), self.page_name(&i.page),
            i.x, i.y, i.w, r.y1 - r.y0, i.z);
        if i.kind == Kind::Text { let _ = write!(s, ", {:.0}px", font(i)); }
        if i.priority == crate::board::Priority::Disabled { s += ", disabled: to be ignored"; }
        let tags = self.tags(i);
        if !tags.is_empty() { let _ = write!(s, "\ntags ([its own] {{from zones it's in}}):{tags}"); }
        let also = self.also_on(i);
        if !also.is_empty() { let _ = write!(s, "\nalso on: {also} (its words, tags and priority are shared)"); }
        if i.added > 0 { let _ = write!(s, "\nadded {}", age(i.added)); }
        let _ = write!(s, "\nid {}, file {}", i.id, i.file);
        if let (Some(w), Some(h)) = (i.iw, i.ih) { let _ = write!(s, ", {w}×{h} pixels"); }
        if let Some(t) = i.seconds { let _ = write!(s, ", {} s", (t * 100.0).round() / 100.0); }
        if let Some(src) = &i.source { let _ = write!(s, "\nfrom {src}"); }
        if let Some(f) = i.frames.as_ref().filter(|f| !f.is_empty()) {
            let _ = write!(s, "\nits picture changes at {} s", f.iter().map(|k| secs(k.t)).collect::<Vec<_>>().join(", "));
        }
        if let Some(g) = &i.generation { s += &self.generation(g); }
        let said = self.b.words_of(i);
        match i.kind {
            Kind::Text => {
                self.read.borrow_mut().push(&i.file);
                let _ = write!(s, "\ntext:\n{}", said.trim_end());
            }
            _ if !said.trim().is_empty() => { let _ = write!(s, "\ncaption: {}", said.trim()); }
            _ => {}
        }
        match i.kind {
            Kind::Timeline => s += "\n(get_timeline says what's on it)",
            Kind::Character => s += "\n(get_character says what it's made of)",
            _ => {}
        }
        s
    }

    fn generation(&self, g: &crate::board::Generation) -> String {
        let mut s = format!("\ngenerated with {}", g.model);
        if let Some(a) = &g.aspect_ratio { let _ = write!(s, ", {a}"); }
        if let Some(r) = &g.resolution { let _ = write!(s, ", {r}"); }
        if let Some(c) = g.cost { let _ = write!(s, ", ${c}"); }
        let refs: Vec<String> = g.references.iter()
            .map(|r| r.item.as_ref().and_then(|id| self.b.item(id)).map_or("one that's gone".into(), |i| format!("#{}", i.n))).collect();
        if !refs.is_empty() { let _ = write!(s, ", from the images {}", refs.join(", ")); }
        let _ = write!(s, "\nprompt: {}", g.prompt.trim());
        s
    }
}

fn font(i: &Item) -> f64 {
    i.font.unwrap_or(28.0)
}
