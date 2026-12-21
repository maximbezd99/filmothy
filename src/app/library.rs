//! The library: the folder holding every board, one subfolder each.

use crate::board::{Stamp, display_path, peek::{self, Peek}};
use crate::error::{Error, Result};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::Mutex};

/// Deleted boards are kept here, inside the library.
const TRASH: &str = ".trash";

pub struct Library {
    pub dir: PathBuf,
    /// Each board's summary, read again only when its index file changes
    /// (the home screen asks often).
    peeks: Mutex<HashMap<PathBuf, (Stamp, Peek)>>,
}

impl Library {
    pub fn new(dir: PathBuf) -> Library {
        Library { dir, peeks: Mutex::default() }
    }

    /// A board's summary, without opening it.
    pub fn peek(&self, dir: &Path) -> Option<Peek> {
        let stamp = Stamp::of(&fs::metadata(dir.join(crate::board::INDEX_FILE)).ok()?);
        if let Some((s, p)) = self.peeks.lock().unwrap().get(dir) {
            if *s == stamp {
                return Some(p.clone());
            }
        }
        let peek = peek::read(dir)?;
        self.peeks.lock().unwrap().insert(dir.to_path_buf(), (stamp, peek.clone()));
        Some(peek)
    }

    /// The names of the boards in it.
    pub fn names(&self) -> Vec<String> {
        fs::read_dir(&self.dir).into_iter().flatten().flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect()
    }

    /// The folder of the board called `name`, which must exist.
    pub fn board_dir(&self, name: &str) -> Result<PathBuf> {
        let name = board_name(name)?;
        let dir = self.dir.join(&name);
        if dir.is_dir() {
            return Ok(dir);
        }
        // Same name in another case: that's the one.
        match self.names().into_iter().find(|n| n.eq_ignore_ascii_case(&name)) {
            Some(n) => Ok(self.dir.join(n)),
            None => Err(Error::not_found(format!("there's no board called \"{name}\""))),
        }
    }

    /// A new board's folder.
    pub fn create(&self, name: &str) -> Result<String> {
        let name = board_name(name)?;
        fs::create_dir_all(&self.dir).map_err(|e| Error::invalid(format!("couldn't create the library folder {}: {e}", display_path(&self.dir))))?;
        if self.board_dir(&name).is_ok() {
            return Err(Error::invalid(format!("there's already a board called \"{name}\"")));
        }
        fs::create_dir(self.dir.join(&name)).map_err(|e| Error::invalid(format!("couldn't create the board: {e}")))?;
        Ok(name)
    }

    /// Move a board's folder to the library's trash. -> where it went.
    pub fn trash(&self, dir: &Path) -> Result<PathBuf> {
        let old = name_of(dir);
        let trash = self.dir.join(TRASH);
        fs::create_dir_all(&trash)?;
        let mut dest = trash.join(&old);
        let mut n = 2;
        while dest.exists() {
            dest = trash.join(format!("{old} {n}"));
            n += 1;
        }
        fs::rename(dir, &dest).map_err(|e| Error::invalid(format!("couldn't delete the board: {e}")))?;
        Ok(dest)
    }
}

/// A board name, checked: it's used as a folder name.
pub fn board_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Error::invalid("give the board a name"));
    }
    if name.starts_with('.') || name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err(Error::invalid("a board name can't start with a dot or contain / \\ : * ? \" < > |"));
    }
    if name.chars().count() > 80 {
        return Err(Error::invalid("that name is too long (80 characters at most)"));
    }
    Ok(name.to_string())
}

pub fn name_of(dir: &Path) -> String {
    dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A path the user typed: `~` is their home folder.
pub fn expand_path(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if let (Some(rest), Some(home)) = (raw.strip_prefix('~'), dirs::home_dir()) {
        return home.join(rest.trim_start_matches(['/', '\\']));
    }
    PathBuf::from(raw)
}
