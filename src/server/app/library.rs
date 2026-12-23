use crate::board::{Board, Gone, Stamp, TRASH_DIR, Trash, display_path, peek::{self, Peek}};
use crate::error::{Error, Result};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, sync::Mutex};

pub struct Library {
    pub dir: PathBuf,
    /// Read again only when a board's index file changes: the home screen asks often.
    peeks: Mutex<HashMap<PathBuf, (Stamp, Peek)>>,
}

impl Library {
    pub fn new(dir: PathBuf) -> Library {
        Library { dir, peeks: Mutex::default() }
    }

    pub fn peek(&self, dir: &Path) -> Option<Peek> {
        let stamp = Stamp::of(&fs::metadata(dir.join(crate::board::INDEX_FILE)).ok()?);
        if let Some((s, p)) = self.peeks.lock().unwrap().get(dir)
            && *s == stamp {
                return Some(p.clone());
            }
        let peek = peek::read(dir)?;
        self.peeks.lock().unwrap().insert(dir.to_path_buf(), (stamp, peek.clone()));
        Some(peek)
    }

    pub fn names(&self) -> Vec<String> {
        fs::read_dir(&self.dir).into_iter().flatten().flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect()
    }

    pub fn board_dir(&self, name: &str) -> Result<PathBuf> {
        let name = board_name(name)?;
        let dir = self.dir.join(&name);
        if dir.is_dir() {
            return Ok(dir);
        }
        match self.names().into_iter().find(|n| n.eq_ignore_ascii_case(&name)) {
            Some(n) => Ok(self.dir.join(n)),
            None => Err(Error::not_found(format!("there's no board called \"{name}\""))),
        }
    }

    pub fn create(&self, name: &str) -> Result<String> {
        let name = board_name(name)?;
        fs::create_dir_all(&self.dir).map_err(|e| Error::invalid(format!("couldn't create the library folder {}: {e}", display_path(&self.dir))))?;
        if self.board_dir(&name).is_ok() {
            return Err(Error::invalid(format!("there's already a board called \"{name}\"")));
        }
        fs::create_dir(self.dir.join(&name)).map_err(|e| Error::invalid(format!("couldn't create the board: {e}")))?;
        Ok(name)
    }

    /// By the boards' names.
    pub fn trash(&self) -> Trash<String> {
        Trash::of(&self.dir)
    }

    pub fn delete(&self, dir: &Path) -> Result<()> {
        let (name, mut trash) = (name_of(dir), self.trash());
        let to = free_name(&name, |n| trash.path(n).exists());
        let dest = trash.path(&to);
        trash.put(dir, &dest, name).map_err(|e| Error::invalid(format!("couldn't delete the board: {e}")))?;
        trash.save().map(|_| ())
    }

    /// -> its name now: another board may have the one it had.
    pub fn restore(&self, folder: &str) -> Result<String> {
        let mut trash = self.trash();
        let was = trash.get(folder).filter(|_| self.trashed_dir(folder).is_ok()).map(|g| g.was.clone())
            .ok_or_else(|| Error::not_found("that board is no longer in the trash"))?;
        let name = free_name(&was, |n| self.board_dir(n).is_ok());
        trash.take(folder, &self.dir.join(&name)).map_err(|e| Error::invalid(format!("couldn't restore the board: {e}")))?;
        trash.save()?;
        Ok(name)
    }

    pub fn trashed_dir(&self, folder: &str) -> Result<PathBuf> {
        let dir = self.dir.join(TRASH_DIR).join(board_name(folder)?);
        dir.is_dir().then_some(dir).ok_or_else(|| Error::not_found("that board is no longer in the trash"))
    }

    /// Erases what's been in the trash for `KEPT_FOR`. A board there that nothing's known of counts as
    /// deleted now. -> whether anything changed.
    pub fn tidy_trash(&self, now: u64) -> Result<bool> {
        let mut trash = self.trash();
        for name in trash.look() {
            if Board::is_board(&trash.path(&name)) {
                trash.record(name.clone(), name, now);
            }
        }
        let due = trash.due(now);
        erase(&mut trash, &due)
    }

    pub fn empty_trash(&self) -> Result<bool> {
        let mut trash = self.trash();
        let all = trash.all().to_vec();
        erase(&mut trash, &all)
    }
}

/// All it can, though one of them can't be. -> whether anything changed.
fn erase(trash: &mut Trash<String>, gone: &[Gone<String>]) -> Result<bool> {
    let erased = gone.iter().map(|g| trash.erase(&g.name)).fold(Ok(()), Result::and);
    let changed = trash.save()?;
    erased.map(|()| changed)
}

/// `name`, or with the first number that makes it free.
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let numbered = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.to_string()).chain(numbered).find(|n| !taken(n)).unwrap()
}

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

pub fn expand_path(raw: &str) -> PathBuf {
    let raw = raw.trim();
    if let (Some(rest), Some(home)) = (raw.strip_prefix('~'), dirs::home_dir()) {
        return home.join(rest.trim_start_matches(['/', '\\']));
    }
    PathBuf::from(raw)
}
