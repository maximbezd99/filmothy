//! Finding things by the very words written on them.

use crate::app::AppState;
use crate::board::{Board, Kind, Pick, Words, pick};
use crate::error::{Error, Result};
use std::collections::HashSet;

/// Items that have the words, best first: those with the phrase as it's asked (where a word begins, then inside one), those with each of its words,
/// then those generated with a prompt that has it.
#[derive(Default)]
pub struct WithWords {
    /// Ids.
    pub phrase: Vec<String>,
    pub each: Vec<String>,
    pub prompt: Vec<String>,
    pub pages: Vec<String>,
    pub tags: Vec<String>,
    /// How many have a tag marked `skip`, so that they're left out.
    pub left_out: usize,
}

impl AppState {
    pub async fn with_words(&self, query: &str, among: &Pick) -> Result<WithWords> {
        if query.trim().is_empty() {
            return Err(Error::invalid("say what to look for in `query`"));
        }
        self.read(|b| with_words(b, query, among)).await
    }
}

fn with_words(b: &Board, query: &str, among: &Pick) -> Result<WithWords> {
    let phrase = Words::phrase(query);
    let each: Vec<Words> = query.split_whitespace().map(Words::phrase).collect();
    let found = pick(b, among)?;
    let mut out = WithWords { left_out: found.left_out.iter().map(|l| l.1).sum(), ..Default::default() };
    let mut items = found.items;
    crate::app::in_reading_order(b, &mut items);
    let (mut seen, mut inside) = (HashSet::new(), vec![]);
    for i in items {
        let said = b.words_of(i);
        let list = if phrase.is_in(&said) {
            if phrase.begins_a_word(&said) { &mut out.phrase } else { &mut inside }
        } else if each.len() > 1 && each.iter().all(|w| w.is_in(&said)) {
            &mut out.each
        } else if i.kind != Kind::Text && i.generation.as_ref().is_some_and(|g| phrase.is_in(&g.prompt)) {
            &mut out.prompt
        } else {
            continue;
        };
        // The same thing on several pages is one hit; its row says where else it is.
        if seen.insert(&i.file) {
            list.push(i.id.clone());
        }
    }
    out.phrase.append(&mut inside);
    out.pages = b.pages().iter().filter(|p| phrase.is_in(&p.name)).map(|p| p.name.clone()).collect();
    out.tags = b.tags().iter().filter(|t| phrase.is_in(&t.name)).map(|t| t.name.clone()).collect();
    Ok(out)
}
