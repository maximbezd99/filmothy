//! Which texts a phrase is found in, and which name was meant.

use regex::{Regex, RegexBuilder};

/// Case is ignored. A phrase that begins or ends with a digit isn't found inside a longer number:
/// `S10` is in `S10a take 1`, not in `S100a`.
#[derive(Clone, Debug)]
pub struct Words(Regex);

impl Words {
    pub fn phrase(phrase: &str) -> Words {
        let phrase = phrase.trim();
        let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
        let mut pattern = regex::escape(phrase);
        // A line break in one is any space in the other.
        if phrase.split_whitespace().count() > 1 {
            pattern = phrase.split_whitespace().map(regex::escape).collect::<Vec<_>>().join(r"\s+");
        }
        let before = if digit(phrase.chars().next()) { r"(?:^|[^0-9])" } else { "" };
        let after = if digit(phrase.chars().last()) { r"(?:$|[^0-9])" } else { "" };
        let whole = format!("{before}({pattern}){after}");
        Words(RegexBuilder::new(&whole).case_insensitive(true).multi_line(true).build().expect("an escaped phrase is a pattern"))
    }

    pub fn is_in(&self, text: &str) -> bool {
        self.0.is_match(text)
    }

    /// Whether it's found where a word begins: `review` in "for review", not in "Preview".
    pub fn begins_a_word(&self, text: &str) -> bool {
        self.0.captures_iter(text).filter_map(|c| c.get(1).or(c.get(0)))
            .any(|m| !text[..m.start()].chars().next_back().is_some_and(char::is_alphanumeric))
    }

    /// Where the first match is, in bytes.
    pub fn find(&self, text: &str) -> Option<(usize, usize)> {
        let c = self.0.captures(text)?;
        c.get(1).or(c.get(0)).map(|m| (m.start(), m.end()))
    }
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let changed = diagonal + usize::from(ca != *cb);
            diagonal = row[j + 1];
            row[j + 1] = changed.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// The names closest to `key`, best first; all of them in their order when there are few.
pub fn nearest<'a>(key: &str, names: impl Iterator<Item = &'a str>, most: usize) -> Vec<&'a str> {
    let names: Vec<&str> = names.collect();
    if names.len() <= most {
        return names;
    }
    let key = key.trim().to_lowercase();
    let far = |n: &str| {
        let n: String = n.to_lowercase().chars().take(60).collect();
        let apart = distance(&key, &n) * 2;
        if n.contains(&key) || key.contains(&n) { apart.min(3) } else { apart }
    };
    let mut ranked: Vec<(usize, usize)> = names.iter().enumerate().map(|(i, n)| (far(n), i)).collect();
    ranked.sort_unstable();
    ranked.into_iter().take(most).map(|(_, i)| names[i]).collect()
}

/// How long ago that was (Unix seconds): `3 h ago`.
pub fn age(then: u64) -> String {
    match super::now().saturating_sub(then) / 3600 {
        0 => "in the last hour".into(),
        h @ 1..=47 => format!("{h} h ago"),
        h => format!("{} days ago", h / 24),
    }
}

/// The first few, and how many more there are.
pub fn few<T>(all: impl Iterator<Item = T>, say: impl Fn(T) -> String) -> String {
    let mut said: Vec<String> = vec![];
    let mut more = 0;
    for x in all {
        if said.len() < 3 { said.push(say(x)) } else { more += 1 }
    }
    said.join(", ") + &if more > 0 { format!(" and {more} more") } else { String::new() }
}
