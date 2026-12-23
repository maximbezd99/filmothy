//! A board's id, kept in its folder: it stays the same whatever the board is called and wherever it's moved.

use super::names::move_to;
use crate::error::{Error, Result};
use std::{fs, io::Write, path::Path};

const FILE: &str = ".filmothy-id";
const LONG: usize = 6;
/// No vowels, so none is a word, and none that look alike. The first is a letter, so none is a number.
const LETTERS: &[u8] = b"bcdfghjkmnpqrstvwxz";
const SIGNS: &[u8] = b"bcdfghjkmnpqrstvwxz23456789";

fn is_id(text: &str) -> bool {
    text.len() == LONG && LETTERS.contains(&text.as_bytes()[0]) && text.bytes().all(|b| SIGNS.contains(&b))
}

/// None: it has none yet.
pub fn read(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join(FILE)).ok()?;
    Some(text.trim()).filter(|t| is_id(t)).map(str::to_string)
}

/// The one it has, or a new one.
pub fn of(dir: &Path) -> Result<String> {
    read(dir).map_or_else(|| give(dir, |_| false), Ok)
}

/// A new one, that isn't `taken`.
pub fn give(dir: &Path, taken: impl Fn(&str) -> bool) -> Result<String> {
    let id = std::iter::repeat_with(random).find(|id| !taken(id)).expect("there's no end of them");
    let tmp = dir.join(format!("{FILE}.tmp"));
    let written = fs::File::create(&tmp).and_then(|mut f| {
        writeln!(f, "{id}")?;
        f.sync_all()
    });
    written.and_then(|()| move_to(&tmp, &dir.join(FILE))).map_err(|e| Error::internal(format!("couldn't give {} an id: {e}", dir.display())))?;
    Ok(id)
}

/// When it got it: a copy of the folder has the same id, but got it later. Not the date it was created or changed,
/// which programs that copy may copy too.
#[cfg(unix)]
pub fn since(dir: &Path) -> Option<impl Ord + use<>> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(dir.join(FILE)).ok().map(|m| (m.ctime(), m.ctime_nsec()))
}

#[cfg(not(unix))]
pub fn since(dir: &Path) -> Option<impl Ord + use<>> {
    fs::metadata(dir.join(FILE)).ok()?.created().ok()
}

fn random() -> String {
    let mut b = [0u8; LONG * 2];
    getrandom::fill(&mut b).expect("the system has no random numbers");
    b.as_chunks::<2>().0.iter().enumerate().map(|(n, two)| {
        let from = if n == 0 { LETTERS } else { SIGNS };
        from[usize::from(u16::from_ne_bytes(*two)) % from.len()] as char
    }).collect()
}
