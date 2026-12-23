use crate::board::{Board, Gone, Stamp, TRASH_DIR, Trash, id, nearest, peek::{self, Peek}, real_folder, real_path};
use crate::error::{Error, Result};
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, sync::Mutex};

pub struct Library {
    pub dir: PathBuf,
    /// Read again only when a board's index file changes: the home screen asks often.
    peeks: Mutex<HashMap<PathBuf, (Stamp, Peek)>>,
    /// The boards' folders by their ids, as last looked through.
    places: Mutex<HashMap<String, PathBuf>>,
}

/// A board in the library.
pub struct Shelved {
    pub id: String,
    pub root: PathBuf,
}

impl Shelved {
    pub fn name(&self) -> String {
        name_of(&self.root)
    }
}

impl Library {
    pub fn new(dir: PathBuf) -> Library {
        Library { dir, peeks: Mutex::default(), places: Mutex::default() }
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

    /// Every board. A folder that has no id yet is given one.
    pub fn all(&self) -> Vec<Shelved> {
        let mut places = self.places.lock().unwrap();
        let mut folders: Vec<PathBuf> = folders_in(&self.dir).iter().filter_map(|d| real_folder(d).ok()).collect();
        let known = |f: &PathBuf| id::read(f).is_some_and(|id| places.get(&id) == Some(f));
        // Of a board and its copy, the one known by the id keeps it, or else the one that got it first.
        folders.sort_by_cached_key(|f| (f.is_symlink(), !known(f), id::since(f), f.clone()));
        let deleted: HashSet<String> = folders_in(&self.dir.join(TRASH_DIR)).iter().filter_map(|f| id::read(f)).collect();
        let mut found = HashMap::new();
        for f in folders {
            let id = if known(&f) { Ok(id::read(&f)) } else { id_among(&f, &found, &deleted) };
            match id {
                Ok(Some(id)) => { found.insert(id, f); }
                Ok(None) => {}
                Err(e) => eprintln!("{} can't be shown: {e}", f.display()),
            }
        }
        places.clone_from(&found);
        found.into_iter().map(|(id, root)| Shelved { id, root }).collect()
    }

    pub fn root_of(&self, id: &str) -> Result<PathBuf> {
        let known = self.places.lock().unwrap().get(id).cloned();
        if let Some(root) = known.filter(|r| id::read(r).as_deref() == Some(id)) {
            return Ok(root);
        }
        let all = self.all();
        match all.iter().find(|b| b.id == id) {
            Some(b) => Ok(b.root.clone()),
            None => Err(Error::not_found(self.no_board(id, &all))),
        }
    }

    fn no_board(&self, said: &str, all: &[Shelved]) -> String {
        let call = |b: &Shelved| format!("{} \"{}\"", b.id, b.name());
        if let Some(b) = by_name(all, said) {
            return format!("boards are said by id, not by name: \"{}\" is {}", b.name(), b.id);
        }
        if let Some((_, g)) = self.trashed().iter().find(|(id, _)| id == said) {
            return format!("the board {said} \"{}\" was deleted (it's in the trash: the user can restore it)", g.was);
        }
        let names: Vec<String> = all.iter().map(Shelved::name).collect();
        let near: Vec<String> = nearest(said, names.iter().map(String::as_str), 8).into_iter().filter_map(|n| by_name(all, n)).map(call).collect();
        let there = match (near.len(), all.len()) {
            (_, 0) => "there are no boards yet".to_string(),
            (n, all) if n == all => format!("there are: {}", near.join(", ")),
            (_, all) => format!("some of the {all} there are: {}", near.join(", ")),
        };
        format!("there's no board with the id \"{said}\" ({there})")
    }

    /// For people, who know a board by its name. -> its id
    pub fn called(&self, name: &str) -> Result<String> {
        let all = self.all();
        by_name(&all, name).map(|b| b.id.clone()).ok_or_else(|| Error::not_found(format!("there's no board called \"{name}\"")))
    }

    /// -> its id
    pub fn create(&self, name: &str) -> Result<String> {
        let name = board_name(name)?;
        fs::create_dir_all(&self.dir).map_err(|e| Error::invalid(format!("couldn't create the library folder {}: {e}", self.dir.display())))?;
        self.free_but_for(&name, None)?;
        fs::create_dir(self.dir.join(&name)).map_err(|e| Error::invalid(format!("couldn't create the board: {e}")))?;
        self.called(&name)
    }

    /// An error if another board than `mine` has that name.
    pub fn free_but_for(&self, name: &str, mine: Option<&str>) -> Result<()> {
        match by_name(&self.all(), name) {
            Some(b) if mine != Some(b.id.as_str()) => Err(Error::invalid(format!("there's already a board called \"{}\" ({})", b.name(), b.id))),
            _ => Ok(()),
        }
    }

    /// By the boards' names.
    pub fn trash(&self) -> Trash<String> {
        Trash::of(&self.dir)
    }

    /// The deleted boards with their ids, the last deleted first.
    pub fn trashed(&self) -> Vec<(String, Gone<String>)> {
        let trash = self.trash();
        trash.all().rev().filter_map(|g| Some((id::of(&trash.path(&g.name)).ok()?, g.clone()))).collect()
    }

    fn in_trash(&self, id: &str) -> Result<Gone<String>> {
        self.trashed().into_iter().find(|t| t.0 == id).map(|t| t.1).ok_or_else(|| Error::not_found("that board is no longer in the trash"))
    }

    pub fn trashed_dir(&self, id: &str) -> Result<PathBuf> {
        Ok(self.trash().path(&self.in_trash(id)?.name))
    }

    pub fn delete(&self, dir: &Path) -> Result<()> {
        let (name, mut trash) = (name_of(dir), self.trash());
        let to = free_name(&name, |n| trash.path(n).exists());
        let dest = trash.path(&to);
        trash.put(dir, &dest, name).map_err(|e| Error::invalid(format!("couldn't delete the board: {e}")))?;
        trash.save().map(|_| ())
    }

    pub fn restore(&self, id: &str) -> Result<()> {
        let (gone, mut trash) = (self.in_trash(id)?, self.trash());
        let name = free_name(&gone.was, |n| self.called(n).is_ok());
        trash.take(&gone.name, &self.dir.join(&name)).map_err(|e| Error::invalid(format!("couldn't restore the board: {e}")))?;
        trash.save().map(|_| ())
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
        let all = trash.all().cloned().collect::<Vec<_>>();
        erase(&mut trash, &all)
    }
}

fn folders_in(dir: &Path) -> Vec<PathBuf> {
    let there = fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.'));
    there.map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

/// The one it has, or a new one if that's the id of another of those `found`, or of one that was `deleted`.
/// None: it's a link to that other one.
fn id_among(folder: &Path, found: &HashMap<String, PathBuf>, deleted: &HashSet<String>) -> Result<Option<String>> {
    let has = id::read(folder);
    match has.as_ref().map(|id| (found.get(id), deleted.contains(id))) {
        Some((None, false)) => Ok(has),
        Some((Some(other), _)) if real_path(other)? == real_path(folder)? => Ok(None),
        _ => id::give(folder, |id| found.contains_key(id) || deleted.contains(id)).map(Some),
    }
}

/// With only its case different, a name finds the same board: folders don't tell cases apart everywhere.
fn by_name<'a>(all: &'a [Shelved], name: &str) -> Option<&'a Shelved> {
    let name = name.trim();
    let same = |b: &&Shelved| b.name() == name;
    all.iter().find(same).or_else(|| all.iter().find(|b| b.name().to_lowercase() == name.to_lowercase()))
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
