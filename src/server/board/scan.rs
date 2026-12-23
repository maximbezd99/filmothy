use super::names::{hidden, in_use, unique_path};
use super::{AUDIO_DIR, Board, CHARACTERS_DIR, IMAGES_DIR, Item, Kind, Map, Stamp, TEXTS_DIR, TIMELINES_DIR, VIDEOS_DIR, default_page_id, sanitize};
use crate::error::Result;
use crate::media::{mp4::video_info, sniff::{ext_of, has_ext}};
use super::model::{AUDIO_EXTS, IMAGE_EXTS, VIDEO_EXTS};
use std::{fs, path::Path};

/// Made without the board, as it takes a while on a large one, then given to `Board::apply`.
pub struct Listing {
    now: Map<String, Stamp>,
    listed: Vec<(Kind, String)>,
}

impl Listing {
    pub fn of(root: &Path) -> Listing {
        let mut now: Map<String, Stamp> = Map::default();
        let mut listed = vec![];
        for kind in [Kind::Image, Kind::Video, Kind::Text, Kind::Audio, Kind::Timeline, Kind::Character] {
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

/// On several threads, as the system answers several at once: on a large board this is most of a scan.
fn stamps(entries: Vec<fs::DirEntry>) -> Vec<(String, Stamp)> {
    let one = |e: &fs::DirEntry| {
        // From the folder: quicker than from the whole path, but it doesn't follow a link.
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
    pub fn rescan(&mut self) -> Result<bool> {
        self.move_dropped()?;
        Ok(self.apply(Listing::of(&self.root.clone())))
    }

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
            match fs::rename(&path, dest) {
                // Still being copied in: it's moved the next time.
                Err(e) if in_use(&e) => {}
                moved => moved?,
            }
        }
        Ok(())
    }

    /// `listing` may be a moment old: what the board did since is checked again.
    pub fn apply(&mut self, listing: Listing) -> bool {
        let Listing { now, listed } = listing;
        let root = self.root.clone();
        // An older board may have files elsewhere: those are looked at on their own.
        let in_folders = |f: &str| [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR, AUDIO_DIR, TIMELINES_DIR, CHARACTERS_DIR].iter()
            .any(|d| f.strip_prefix(d).is_some_and(|r| r.starts_with('/') && !r[1..].contains('/')));
        let listable = |i: &Item| !in_folders(&i.file) || !hidden(Path::new(&i.file)) && has_ext(Path::new(&i.file), i.kind.exts());
        let gone = self.remove_where(|i| !(now.contains_key(&i.file) || listable(i) && root.join(&i.file).is_file()));
        let mut changed = !gone.is_empty();
        let found: Vec<(Kind, String)> = listed.into_iter().filter(|(_, rel)| !self.by_file.contains_key(rel) && root.join(rel).is_file()).collect();
        changed |= !found.is_empty();
        self.add_found(found);
        changed |= self.fill_video_sizes(true);
        let restated = self.files.get_mut().unwrap().restat(&root, now);
        for f in &restated {
            self.changed_file(f);
            if self.places(f).next().is_some_and(|i| i.kind.is_words()) {
                self.changes.outside.push(f.clone());
            }
        }
        changed || !restated.is_empty()
    }

    fn add_found(&mut self, found: Vec<(Kind, String)>) {
        let corner = self.beside();
        for (n, (kind, rel)) in found.into_iter().enumerate() {
            let path = self.root.join(&rel);
            let item = self.found_item(corner, n, kind, rel, &path);
            self.push(item);
        }
    }

    /// The top left corner of the free space to the right of everything.
    pub(super) fn beside(&self) -> (f64, f64) {
        let items = &self.index.items;
        let x = items.iter().map(|i| i.x + i.w).fold(f64::NEG_INFINITY, f64::max);
        let y = items.iter().map(|i| i.y).fold(f64::INFINITY, f64::min);
        (if x.is_finite() { x + 80.0 } else { 0.0 }, if y.is_finite() { y } else { 0.0 })
    }

    /// For the `n`-th of the files found, laid out in rows from `corner`. `path`: where it is now.
    pub(super) fn found_item(&mut self, corner: (f64, f64), n: usize, kind: Kind, rel: String, path: &Path) -> Item {
        let page = self.index.pages.first().map(|p| p.id.clone()).unwrap_or_else(default_page_id);
        let size = (kind == Kind::Image).then(|| imagesize::size(path).ok()).flatten();
        let at = (corner.0 + (n % 4) as f64 * 340.0, corner.1 + (n / 4) as f64 * 340.0);
        let w = match kind { Kind::Text => 260.0, Kind::Image | Kind::Video => 300.0, _ => kind.default_width() };
        let mut item = self.new_item(kind, rel, at, w, page);
        (item.iw, item.ih) = (size.as_ref().map(|s| s.width as u32), size.as_ref().map(|s| s.height as u32));
        item
    }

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

    /// `recent`: only files changed in the last 10 minutes, as one still being copied in can't be read yet.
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
