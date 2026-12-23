//! Which items are meant: the same way of saying it wherever items are read or changed.

use super::{Board, Gone, Item, ItemKey, Kind, Page, Pattern, Tag, Words, Zone, nearest};
use crate::error::{Error, Result};
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::Value;
use utoipa::ToSchema;

/// Which items: those that are all of what's given.
#[derive(Deserialize, Default, Clone, Debug, PartialEq, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Pick {
    /// Only on this page (its name or id). Left out: on every page.
    pub page: Option<String>,
    /// Only with this tag (name or id), whether it's their own or from a zone they're in.
    pub tag: Option<String>,
    /// Only those without any tag, so outside every zone.
    #[serde(default)]
    pub untagged: bool,
    /// Only this kind.
    pub kind: Option<Kind>,
    /// Only those with this phrase in their text or caption. Case is ignored, and a number is only found whole:
    /// `S10` finds "S10a take 1", not "S100a".
    pub text: Option<String>,
    /// The same, for a regular expression, such as `^S07` (starts with) or `take [12]$`.
    pub pattern: Option<String>,
    /// Only what's under this heading (its words, or its number), down to the next one.
    pub under: Option<String>,
    /// Only what's in this part of the page (by its middle): x, y, width, height.
    #[schema(value_type = Option<Vec<f64>>)]
    pub within: Option<[f64; 4]>,
    /// Also those with a tag marked `skip`, left out otherwise unless that tag is the one asked for.
    #[serde(default)]
    pub all: bool,
}

/// `x,y,width,height`, as in an address.
pub fn area(s: &str) -> Result<[f64; 4]> {
    s.split(',').map(|n| n.trim().parse::<f64>().ok()).collect::<Option<Vec<f64>>>().and_then(|v| v.try_into().ok())
        .ok_or_else(|| Error::invalid(format!("`within` is four numbers, x,y,width,height, not {s}")))
}

impl Pick {
    /// Whether it says anything about which.
    pub fn narrows(&self) -> bool {
        *self != Pick { all: self.all, ..Default::default() }
    }
}

/// The items something is done to: their numbers or ids, or a `Pick`.
#[derive(Clone, Debug, PartialEq)]
pub enum Which {
    These(Vec<ItemKey>),
    Pick(Box<Pick>),
}

impl<'de> Deserialize<'de> for Which {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Which, D::Error> {
        let key = |v: Value| serde_json::from_value::<ItemKey>(v).map_err(D::Error::custom);
        match Value::deserialize(d)? {
            Value::Array(list) => list.into_iter().map(key).collect::<std::result::Result<_, _>>().map(Which::These),
            v @ Value::Object(_) => serde_json::from_value(v).map(|p| Which::Pick(Box::new(p))).map_err(D::Error::custom),
            v @ (Value::Number(_) | Value::String(_)) => Ok(Which::These(vec![key(v)?])),
            v => Err(D::Error::custom(format!("items are said by a list of numbers, or by what they are, not {v}"))),
        }
    }
}

impl Which {
    /// Refuses one that would be everything there is.
    pub fn narrows(&self) -> Result<()> {
        match self {
            Which::Pick(p) if !p.narrows() =>
                Err(Error::invalid("`items` says nothing about which: give a page, tag, kind, text, pattern, under or within, or numbers")),
            _ => Ok(()),
        }
    }
}

pub struct Picked<'a> {
    pub page: Option<Page>,
    /// In the board's order.
    pub items: Vec<&'a Item>,
    /// How many items each tag marked `skip` left out.
    pub left_out: Vec<(Tag, usize)>,
}

fn asked(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

impl Board {
    pub fn page_named(&self, key: &str) -> Result<&Page> {
        self.find_page(key).ok_or_else(|| Error::not_found(format!(
            "there's no page called \"{}\" on the board {} (pages: {}{})", key.trim(), self.name(),
            nearest(key, self.pages().iter().map(|p| p.name.as_str()), 8).join(", "), more(self.pages().len(), 8))))
    }

    pub fn tag_named(&self, key: &str) -> Result<&Tag> {
        self.find_tag(key).ok_or_else(|| Error::not_found(match self.tags().len() {
            0 => format!("there's no tag called \"{}\": the board {} has none", key.trim(), self.name()),
            n => format!("there's no tag called \"{}\" on the board {} (tags: {}{})", key.trim(), self.name(),
                nearest(key, self.tags().iter().map(|t| t.name.as_str()), 8).join(", "), more(n, 8)),
        }))
    }

    /// Something in the trash, to be read there.
    pub fn as_trashed(&self, g: &Gone<Item>) -> Item {
        Item { file: format!("{}/{}", super::TRASH_DIR, g.name), ..g.was.clone() }
    }

    /// What's written on it: its text, or its caption or name.
    pub fn words_of(&self, i: &Item) -> std::sync::Arc<str> {
        if i.kind == Kind::Text { self.kept_text(i) } else { std::sync::Arc::from(i.caption.as_str()) }
    }
}

fn more(all: usize, shown: usize) -> String {
    if all > shown { format!(", and {} more", all - shown) } else { String::new() }
}

/// What a `Pick` asks for, looked up.
struct Asked<'a> {
    page: Option<&'a Page>,
    tag: Option<&'a Tag>,
    words: Option<Words>,
    pattern: Option<Pattern>,
    under: Option<super::Section<'a>>,
    within: Option<Zone>,
    zones: super::Map<&'a str, Vec<&'a Zone>>,
}

fn look_up<'a>(b: &'a Board, q: &Pick) -> Result<Asked<'a>> {
    let page = asked(&q.page).map(|key| b.page_named(key)).transpose()?;
    let tag = asked(&q.tag).map(|key| b.tag_named(key)).transpose()?;
    if tag.is_some() && q.untagged {
        return Err(Error::invalid("ask for a tag or for untagged items, not both"));
    }
    if q.within.is_some_and(|w| w[2] <= 0.0 || w[3] <= 0.0) {
        return Err(Error::invalid("`within` is x, y, width, height: its width and height are above 0"));
    }
    if q.within.is_some() && page.is_none() {
        return Err(Error::invalid("`within` is a part of a page: say which `page`"));
    }
    let (words, pattern) = (asked(&q.text).map(Words::phrase), asked(&q.pattern).map(|p| Pattern::new(p, true)).transpose()?);
    let within = q.within.map(|[x, y, w, h]| Zone { id: String::new(), page: String::new(), tag: String::new(), x, y, w, h });
    let mut zones: super::Map<&str, Vec<&Zone>> = super::Map::default();
    for z in b.zones() {
        zones.entry(z.page.as_str()).or_default().push(z);
    }
    let under = asked(&q.under).map(|k| b.section(k, page.map(|p| p.id.as_str()))).transpose()?;
    Ok(Asked { page, tag, words, pattern, under, within, zones })
}

/// Whether an item is all of what's asked for, or which of the `skipped` tags leaves it out.
enum Fits<'a> {
    Yes,
    No,
    But(&'a Tag),
}

impl Asked<'_> {
    fn fits<'t>(&self, b: &Board, q: &Pick, i: &Item, skipped: &[&'t Tag]) -> Result<Fits<'t>> {
        if self.page.is_some_and(|p| i.page != p.id) || q.kind.is_some_and(|k| i.kind != k) || self.under.as_ref().is_some_and(|s| !s.has(i)) {
            return Ok(Fits::No);
        }
        if self.words.is_some() || self.pattern.is_some() {
            let said = b.words_of(i);
            if self.words.as_ref().is_some_and(|w| !w.is_in(&said)) || !self.pattern.as_ref().map_or(Ok(true), |p| p.is_in(&said))? {
                return Ok(Fits::No);
            }
        }
        let by_tag = self.tag.is_some() || q.untagged || !skipped.is_empty();
        let zones = self.zones.get(i.page.as_str()).filter(|_| by_tag);
        let middle = (self.within.is_some() || zones.is_some()).then(|| b.middle(i));
        if self.within.as_ref().is_some_and(|z| !z.has(middle.unwrap())) {
            return Ok(Fits::No);
        }
        let from_zone = |t: &str| zones.is_some_and(|z| z.iter().any(|z| z.tag == t && z.has(middle.unwrap())));
        let has = |t: &Tag| i.tags.contains(&t.id) || from_zone(&t.id);
        if self.tag.is_some_and(|t| !has(t)) || (q.untagged && (!i.tags.is_empty() || zones.is_some_and(|z| z.iter().any(|z| z.has(middle.unwrap()))))) {
            return Ok(Fits::No);
        }
        Ok(skipped.iter().find(|t| has(t)).map_or(Fits::Yes, |t| Fits::But(t)))
    }
}

pub fn pick<'a>(b: &'a Board, q: &Pick) -> Result<Picked<'a>> {
    let a = look_up(b, q)?;
    let skipped: Vec<&Tag> = b.tags().iter().filter(|t| t.skip && !q.all && a.tag.is_none_or(|x| x.id != t.id)).collect();
    let mut left_out: Vec<(Tag, usize)> = vec![];
    let mut items = vec![];
    for i in b.items() {
        match a.fits(b, q, i, &skipped)? {
            Fits::Yes => items.push(i),
            Fits::No => {}
            Fits::But(t) => match left_out.iter_mut().find(|(l, _)| l.id == t.id) {
                Some((_, n)) => *n += 1,
                None => left_out.push((t.clone(), 1)),
            },
        }
    }
    Ok(Picked { page: a.page.cloned(), items, left_out })
}

/// The same for what's in the trash, by where it was and what it said, the last deleted first.
pub fn pick_deleted<'a>(b: &'a Board, q: &Pick) -> Result<Vec<&'a Gone<Item>>> {
    let a = look_up(b, q)?;
    b.trash().rev().filter_map(|g| match a.fits(b, q, &b.as_trashed(g), &[]) {
        Ok(Fits::Yes) => Some(Ok(g)),
        Ok(_) => None,
        Err(e) => Some(Err(e)),
    }).collect()
}
