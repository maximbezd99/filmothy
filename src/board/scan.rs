//! Keeping the index in line with the folder: files dropped into it, added to
//! it or removed from it outside the app.

use super::names::{hidden, unique_path};
use super::{AUDIO_DIR, Board, IMAGES_DIR, Item, Kind, Map, Stamp, TEXTS_DIR, TIMELINES_DIR, VIDEOS_DIR, default_page_id, sanitize};
use crate::error::Result;
use crate::media::{mp4::video_info, sniff::{ext_of, has_ext}};
use super::model::{AUDIO_EXTS, IMAGE_EXTS, VIDEO_EXTS};
use std::{fs, path::Path};

/// What's in a board's images/, videos/, texts/, audio/ and timelines/ folders: each file's
/// stamp, and the files in order. Made without the board (it takes a while
/// on a large one), then given to `Board::apply`.
pub struct Listing {
    now: Map<String, Stamp>,
    listed: Vec<(Kind, String)>,
}

impl Listing {
    pub fn of(root: &Path) -> Listing {
        let mut now: Map<String, Stamp> = Map::default();
        let mut listed = vec![];
        for kind in [Kind::Image, Kind::Video, Kind::Text, Kind::Audio, Kind::Timeline] {
            let Ok(entries) = fs::read_dir(root.join(kind.dir())) else { continue };
            let entries: Vec<fs::DirEntry> = entries.flatten()
                .filter(|e| {
                    let name = e.file_name();
                    let path = Path::new(&name);
                    !hidden(path) && has_ext(path, kind.exts())
                })
                .collect();
            let mut names = stamps(entries);
            names.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, stamp) in names {
                let rel = format!("{}/{name}", kind.dir());
                now.insert(rel.clone(), stamp);
                listed.push((kind, rel));
            }
        }
        Listing { now, listed }
    }
}

/// Each file's name and stamp (files only), looked at on several threads: on
/// a large board that's most of a look through the folder, and the system
/// answers several at once.
fn stamps(entries: Vec<fs::DirEntry>) -> Vec<(String, Stamp)> {
    let one = |e: &fs::DirEntry| {
        // (looked up from the folder: quicker than from the whole path; a link is followed)
        let meta = match e.metadata() {
            Ok(m) if m.file_type().is_symlink() => fs::metadata(e.path()),
            m => m,
        };
        let stamp = Stamp::of(&meta.ok().filter(|m| m.is_file())?);
        Some((e.file_name().into_string().unwrap_or_else(|n| n.to_string_lossy().into_owned()), stamp))
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    if entries.len() < 2000 || threads == 1 {
        return entries.iter().filter_map(one).collect();
    }
    let per = entries.len().div_ceil(threads);
    std::thread::scope(|s| {
        let parts: Vec<_> = entries.chunks(per).map(|part| s.spawn(move || part.iter().filter_map(one).collect::<Vec<_>>())).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    })
}

impl Board {
    /// Sync the index with what's actually on disk:
    /// - images, videos and sounds dropped straight into the board folder are moved into
    ///   images/, videos/ and audio/
    /// - files in the board's folders that aren't indexed yet are added
    /// - items whose file was removed are dropped
    /// - files changed outside the app are read again
    ///
    /// Returns whether anything changed.
    pub fn rescan(&mut self) -> Result<bool> {
        self.move_dropped()?;
        Ok(self.apply(Listing::of(&self.root.clone())))
    }

    /// Move images and videos dropped straight into the board folder into
    /// images/ and videos/ (then `Listing::of` finds them there).
    pub fn move_dropped(&mut self) -> Result<()> {
        for entry in fs::read_dir(&self.root)?.flatten() {
            let path = entry.path();
            if !path.is_file() || hidden(&path) {
                continue;
            }
            let (dir, fallback) = if has_ext(&path, IMAGE_EXTS) {
                (IMAGES_DIR, "image")
            } else if has_ext(&path, VIDEO_EXTS) {
                (VIDEOS_DIR, "video")
            } else if has_ext(&path, AUDIO_EXTS) {
                (AUDIO_DIR, "sound")
            } else {
                continue;
            };
            let stem = sanitize(&path.file_stem().unwrap_or_default().to_string_lossy(), fallback);
            let ext = ext_of(&path).unwrap_or_default();
            let dest = unique_path(&self.root.join(dir), &stem, &ext);
            fs::rename(&path, dest)?;
        }
        Ok(())
    }

    /// Bring the index in line with what `listing` found in the board's
    /// folders. (It may have been made a moment ago, without the board: what
    /// the board did since, it checks again.) -> whether anything changed.
    pub fn apply(&mut self, listing: Listing) -> bool {
        let Listing { now, listed } = listing;
        let root = self.root.clone();
        // (a file somewhere else, from an older board, is looked at on its own; so is one added since)
        let in_folders = |f: &str| [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR, AUDIO_DIR, TIMELINES_DIR].iter().any(|d| f.strip_prefix(d).is_some_and(|r| r.starts_with('/') && !r[1..].contains('/')));
        let listable = |i: &Item| !in_folders(&i.file) || !hidden(Path::new(&i.file)) && has_ext(Path::new(&i.file), i.kind.exts());
        let gone = self.remove_where(|i| !(now.contains_key(&i.file) || listable(i) && root.join(&i.file).is_file()));
        let mut changed = !gone.is_empty();
        // (one moved to the trash since isn't new)
        let found: Vec<(Kind, String)> = listed.into_iter().filter(|(_, rel)| !self.by_file.contains_key(rel) && root.join(rel).is_file()).collect();
        changed |= !found.is_empty();
        self.add_found(found);
        changed |= self.fill_video_sizes(true);
        let restated = self.files.get_mut().unwrap().restat(&root, now);
        for f in &restated {
            self.changed_file(f);
        }
        changed || !restated.is_empty()
    }

    /// Lay new files out in a grid to the right of existing content.
    fn add_found(&mut self, found: Vec<(Kind, String)>) {
        if found.is_empty() {
            return;
        }
        let items = &self.index.items;
        let start_x = items.iter().map(|i| i.x + i.w).fold(f64::NEG_INFINITY, f64::max);
        let start_x = if start_x.is_finite() { start_x + 80.0 } else { 0.0 };
        let start_y = items.iter().map(|i| i.y).fold(f64::INFINITY, f64::min);
        let start_y = if start_y.is_finite() { start_y } else { 0.0 };
        let z = self.next_z();
        let page = self.index.pages.first().map(|p| p.id.clone()).unwrap_or_else(default_page_id);
        for (n, (kind, rel)) in found.into_iter().enumerate() {
            let size = (kind == Kind::Image).then(|| imagesize::size(self.root.join(&rel)).ok()).flatten();
            let at = (start_x + (n % 4) as f64 * 340.0, start_y + (n / 4) as f64 * 340.0);
            let id = self.new_id();
            let w = match kind { Kind::Text => 260.0, Kind::Image | Kind::Video => 300.0, _ => kind.default_width() };
            let mut item = Item::new(id, kind, rel, at, w, z + n as i64, page.clone());
            (item.iw, item.ih) = (size.as_ref().map(|s| s.width as u32), size.as_ref().map(|s| s.height as u32));
            self.push(item);
        }
    }

    /// Record pixel sizes for images indexed before sizes were tracked.
    pub(super) fn fill_image_sizes(&mut self) -> bool {
        let mut any = false;
        for item in self.index.items.iter_mut().filter(|i| i.kind == Kind::Image && i.iw.is_none()) {
            if let Ok(s) = imagesize::size(self.root.join(&item.file)) {
                item.iw = Some(s.width as u32);
                item.ih = Some(s.height as u32);
                any = true;
            }
        }
        self.fill_video_sizes(false) || any
    }

    /// The same for videos. A file still being copied into the folder can't be
    /// read yet, so the folder's look-through tries recent ones again (`recent`).
    fn fill_video_sizes(&mut self, recent: bool) -> bool {
        let mut filled = vec![];
        for item in self.index.items.iter_mut().filter(|i| i.kind == Kind::Video && i.iw.is_none()) {
            let path = self.root.join(&item.file);
            let age = || fs::metadata(&path).ok()?.modified().ok()?.elapsed().ok();
            if recent && age().is_some_and(|a| a.as_secs() > 600) {
                continue;
            }
            if let Some(v) = video_info(&path) {
                (item.iw, item.ih, item.seconds) = (Some(v.width), Some(v.height), v.seconds);
                filled.push(item.id.clone());
            }
        }
        for id in &filled {
            self.changed(id);
        }
        !filled.is_empty()
    }
}
