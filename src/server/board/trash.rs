//! A `.trash` folder: a board's holds the files of its deleted items, the library's whole boards.
//! What the folder holds is what's in the trash. `.deleted.json` in it says since when, and what each was.

use super::{Board, FRAMES_DIR, Item, Kind, POSTERS_DIR, now, resolve_in};
use super::names::{move_to, unique_path};
use crate::error::{Error, Result};
use crate::media::{mp4::video_info, sniff::{ext_of, has_ext}, thumbs};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{collections::HashSet, fs, path::{Path, PathBuf}};

pub const TRASH_DIR: &str = ".trash";
const RECORDS: &str = ".deleted.json";

/// In seconds. The page says the same (src/web/ui/trash.js).
pub const KEPT_FOR: u64 = 7 * 24 * 3600;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Gone<T> {
    /// Its name in the folder.
    pub name: String,
    /// When it was deleted (Unix seconds).
    pub at: u64,
    pub was: T,
}

impl<T> Gone<T> {
    pub fn until(&self) -> u64 {
        self.at.saturating_add(KEPT_FOR)
    }
}

pub struct Trash<T> {
    dir: PathBuf,
    gone: Vec<Gone<T>>,
    unsaved: bool,
}

impl<T: Serialize + DeserializeOwned + Clone> Trash<T> {
    pub fn of(root: &Path) -> Trash<T> {
        let dir = root.join(TRASH_DIR);
        let gone = fs::read(dir.join(RECORDS)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Trash { dir, gone, unsaved: false }
    }

    /// -> whether there was anything to save.
    pub fn save(&mut self) -> Result<bool> {
        if !self.unsaved {
            return Ok(false);
        }
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(".deleted.json.tmp");
        fs::write(&tmp, serde_json::to_vec(&self.gone)?)?;
        fs::rename(&tmp, self.dir.join(RECORDS))?;
        self.unsaved = false;
        Ok(true)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn all(&self) -> &[Gone<T>] {
        &self.gone
    }

    pub fn get(&self, name: &str) -> Option<&Gone<T>> {
        self.gone.iter().find(|g| g.name == name)
    }

    /// Moves `from` in, to the free place `to` in the folder.
    pub fn put(&mut self, from: &Path, to: &Path, was: T) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        move_to(from, to)?;
        self.record(to.file_name().unwrap_or_default().to_string_lossy().into_owned(), was, now());
        Ok(())
    }

    pub fn take(&mut self, name: &str, to: &Path) -> Result<()> {
        move_to(&self.path(name), to)?;
        self.forget(name);
        Ok(())
    }

    pub fn record(&mut self, name: String, was: T, at: u64) {
        // Someone may have taken out another by this name.
        self.forget(&name);
        self.gone.push(Gone { name, at, was });
    }

    fn forget(&mut self, name: &str) {
        self.gone.retain(|g| g.name != name);
        self.unsaved = true;
    }

    /// Forgets what someone took out of the folder. -> what's there without a record.
    pub fn look(&mut self) -> Vec<String> {
        let there: HashSet<String> = fs::read_dir(&self.dir).into_iter().flatten().flatten()
            .filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect();
        let had = self.gone.len();
        self.gone.retain(|g| there.contains(&g.name));
        self.unsaved |= self.gone.len() != had;
        let known: HashSet<&str> = self.gone.iter().map(|g| g.name.as_str()).collect();
        let mut new: Vec<String> = there.iter().filter(|n| !known.contains(n.as_str())).cloned().collect();
        new.sort();
        new
    }

    pub fn due(&self, now: u64) -> Vec<Gone<T>> {
        self.gone.iter().filter(|g| now >= g.until()).cloned().collect()
    }

    /// What can't be erased stays, to be tried again.
    pub fn erase(&mut self, name: &str) -> Result<()> {
        let path = self.path(name);
        let erased = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        erased.map_err(|e| Error::internal(format!("couldn't erase {}: {e}", path.display())))?;
        self.forget(name);
        Ok(())
    }
}

impl Board {
    /// The last deleted last.
    pub fn trash(&self) -> &[Gone<Item>] {
        self.trash.all()
    }

    /// Whether `tidy_trash` has something to do on a board that isn't open.
    pub fn trash_due(dir: &Path, now: u64) -> bool {
        let mut trash: Trash<Item> = Trash::of(dir);
        trash.look().iter().any(|n| kind_of(&trash.path(n)).is_some()) || !trash.due(now).is_empty()
    }

    /// Erases what's been in the trash for `KEPT_FOR`. A file there that nothing's known of counts as deleted now.
    pub fn tidy_trash(&mut self, now: u64) -> Result<()> {
        let corner = self.beside();
        for (n, name) in self.trash.look().into_iter().enumerate() {
            let path = self.trash.path(&name);
            let Some(kind) = kind_of(&path) else { continue };
            let mut item = self.found_item(corner, n, kind, format!("{}/{name}", kind.dir()), &path);
            if let Some(v) = (kind == Kind::Video).then(|| video_info(&path)).flatten() {
                (item.iw, item.ih, item.seconds) = (Some(v.width), Some(v.height), v.seconds);
            }
            self.trash.record(name, item, now);
        }
        self.erase(self.trash.due(now))
    }

    pub fn empty_trash(&mut self) -> Result<()> {
        self.erase(self.trash.all().to_vec())
    }

    /// All it can, though one of them can't be.
    fn erase(&mut self, gone: Vec<Gone<Item>>) -> Result<()> {
        let (mut erased, mut result) = (vec![], Ok(()));
        for g in gone {
            let rel = format!("{TRASH_DIR}/{}", g.name);
            thumbs::forget(&self.root, &self.root.join(&rel), &[&rel, &g.was.file]);
            match self.trash.erase(&g.name) {
                Ok(()) => erased.push(g.was),
                Err(e) => result = Err(e),
            }
        }
        self.erase_stills(&erased);
        if self.trash.unsaved {
            self.changed_board();
        }
        result
    }

    pub(super) fn throw_away(&mut self, item: &Item) -> Result<Option<String>> {
        let src = self.root.join(&item.file);
        if !src.is_file() {
            return Ok(None);
        }
        let stem = src.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let dest = unique_path(&self.trash.dir, &stem, &ext_of(&src).unwrap_or_default());
        self.trash.put(&src, &dest, item.clone())?;
        self.forget(&item.file);
        Ok(Some(super::names::relative(TRASH_DIR, &dest)))
    }

    /// `trashed`: where it is, as `throw_away` said.
    pub(super) fn take_back(&mut self, item: &Item, trashed: &str, dest: &Path) -> Result<()> {
        let name = trashed.strip_prefix(TRASH_DIR).and_then(|n| n.strip_prefix('/')).unwrap_or_default();
        // Another file may have the name of one that's been erased.
        let there = self.trash.get(name).is_some_and(|g| g.was.id == item.id) && self.trash.path(name).is_file();
        if !there {
            return Err(Error::not_found("the removed file is no longer in .trash"));
        }
        self.trash.take(name, dest)
    }

    /// Not those of a newer video by the same name: they're in the same folder.
    fn erase_stills(&self, erased: &[Item]) {
        let left = self.index.items.iter().chain(self.trash.all().iter().map(|g| &g.was));
        let used: HashSet<&str> = left.flat_map(stills).collect();
        let ours = [POSTERS_DIR, FRAMES_DIR].map(|d| self.root.join(d));
        for rel in erased.iter().flat_map(stills).filter(|s| !used.contains(s)) {
            let Some(path) = resolve_in(&self.root, rel).filter(|p| ours.iter().any(|d| p.starts_with(d))) else { continue };
            thumbs::forget(&self.root, &path, &[rel]);
            let _ = fs::remove_file(&path);
            // Refused while there's anything in it.
            let _ = fs::remove_dir(path.parent().unwrap());
        }
    }
}

fn stills(item: &Item) -> impl Iterator<Item = &str> {
    item.poster.iter().map(String::as_str).chain(item.frames.iter().flatten().map(|f| f.file.as_str()))
}

fn kind_of(path: &Path) -> Option<Kind> {
    if !path.is_file() {
        return None;
    }
    if has_ext(path, Kind::Character.exts()) {
        let is_character = fs::read_to_string(path).is_ok_and(|t| super::character::parse(&t).is_ok());
        return Some(if is_character { Kind::Character } else { Kind::Timeline });
    }
    [Kind::Image, Kind::Video, Kind::Text, Kind::Audio].into_iter().find(|k| has_ext(path, k.exts()))
}
