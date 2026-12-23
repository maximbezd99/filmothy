use super::names::{move_to, relative, unique_path};
use super::changes::Effect;
use super::{Board, Deleted, Item, ItemPatch, Keyframe, Kind, POSTERS_DIR, Place, TEXTS_DIR, sanitize, text_height};
use crate::error::{Error, Result};
use crate::media::{mp4::video_info, sniff::{ext_of, sniff_audio, sniff_image, sniff_video}};
use std::{collections::{HashMap, HashSet}, fs, io::Read, path::{Path, PathBuf}};

fn font_size(f: Option<f64>) -> Option<f64> {
    f.filter(|f| *f > 0.0).map(|f| f.clamp(6.0, 400.0))
}

/// Enough of a file to tell what it is.
pub const MEDIA_HEAD: u64 = 8192;

/// By its first bytes. -> also its extension
pub fn media_kind(head: &[u8]) -> Result<(Kind, &'static str)> {
    sniff_image(head).map(|e| (Kind::Image, e))
        .or_else(|| sniff_video(head).map(|e| (Kind::Video, e)))
        .or_else(|| sniff_audio(head).map(|e| (Kind::Audio, e)))
        .ok_or_else(|| Error::new(crate::error::ErrorKind::Unreadable, "that file is not a supported image, video or sound"))
}

impl Board {
    pub fn add_media(&mut self, bytes: &[u8], name_hint: &str, place: Place, source: Option<String>) -> Result<Item> {
        let (kind, ext) = media_kind(bytes)?;
        self.page_for(place.page.as_deref())?;   // before anything's written
        let dest = self.path_for(kind, name_hint, ext);
        fs::write(&dest, bytes)?;
        self.settle(kind, &dest, &dest, place, source).inspect_err(|_| { let _ = fs::remove_file(&dest); })
    }

    /// Takes a file that's on the same disk: it's moved to the board's folder.
    pub fn adopt(&mut self, src: &Path, name_hint: &str, place: Place, source: Option<String>) -> Result<Item> {
        let mut head = vec![];
        fs::File::open(src)?.take(MEDIA_HEAD).read_to_end(&mut head)?;
        let (kind, ext) = media_kind(&head)?;
        let dest = self.path_for(kind, name_hint, ext);
        self.settle(kind, src, &dest, place, source)
    }

    fn path_for(&mut self, kind: Kind, name_hint: &str, ext: &str) -> PathBuf {
        let stem = Path::new(name_hint).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let fallback = match kind { Kind::Video => "video", Kind::Audio => "sound", _ => "image" };
        let dest = unique_path(&self.root.join(kind.dir()), &sanitize(&stem, fallback), ext);
        self.forget(&relative(kind.dir(), &dest));
        dest
    }

    fn settle(&mut self, kind: Kind, src: &Path, dest: &Path, place: Place, source: Option<String>) -> Result<Item> {
        let (size, seconds) = match kind {
            Kind::Video => { let v = video_info(src); (v.map(|v| (v.width, v.height)), v.and_then(|v| v.seconds)) }
            Kind::Image => (imagesize::size(src).ok().map(|s| (s.width as u32, s.height as u32)), None),
            _ => (None, None),
        };
        let w = place.w.unwrap_or(kind.default_width()).max(20.0);
        let h = if kind == Kind::Audio { super::AUDIO_HEIGHT } else { size.map_or(w, |(iw, ih)| w * ih as f64 / iw.max(1) as f64) };
        let place = self.resolve_place(place, w, h)?;
        let page = self.page_for(place.page.as_deref())?;
        if src != dest {
            move_to(src, dest)?;
        }
        let file = relative(kind.dir(), dest);
        self.changes.files.push(Effect::Made(file.clone()));
        let at = self.place(&place, &page);
        let mut item = self.new_item(kind, file, at, w, page);
        item.caption = place.caption.unwrap_or_default().trim().to_string();
        item.source = source;
        (item.iw, item.ih, item.seconds) = (size.map(|s| s.0), size.map(|s| s.1), seconds);
        self.push(item.clone());
        Ok(item)
    }

    pub fn add_text(&mut self, text: &str, place: Place) -> Result<Item> {
        let w = place.w.unwrap_or(Kind::Text.default_width()).max(20.0);
        let font = font_size(place.font);
        let place = self.resolve_place(place, w, text_height(text, font.unwrap_or(28.0), w))?;
        let page = self.page_for(place.page.as_deref())?;
        let words: Vec<&str> = text.split_whitespace().take(6).collect();
        let stem = sanitize(&words.join("-").to_lowercase(), "note");
        let dest = unique_path(&self.root.join(TEXTS_DIR), &stem, "md");
        let file = relative(TEXTS_DIR, &dest);
        self.forget(&file);
        fs::write(&dest, text)?;
        self.changes.files.push(Effect::Made(file.clone()));
        let at = self.place(&place, &page);
        let mut item = self.new_item(Kind::Text, file, at, w, page);
        item.font = font;
        self.push(item.clone());
        Ok(item)
    }

    pub fn update(&mut self, id: &str, mut patch: ItemPatch) -> Result<Item> {
        let now = self.find_item(id)?.clone();
        let id = now.id.as_str();
        if let Some(key) = patch.zone.take() {
            self.place_in_zone(&now, &key, &mut patch)?;
        }
        super::layout::within_reach([patch.x, patch.y, patch.w])?;
        let page = match patch.page.as_deref() {
            Some(key) => {
                let page = self.page_without(&now, key)?;
                if page != now.page && self.original(&now).is_some() {
                    return Err(Error::invalid("a reference can't be moved to another page: move the original, or add a reference there"));
                }
                Some(page)
            }
            None => None,
        };
        if let Some(text) = patch.text.take().filter(|_| now.kind == Kind::Text) {
            self.rewrite(&now, &text)?;
        }
        if let Some(tags) = patch.tags.take() {
            patch.tags = Some(self.known_tags(tags));
        }
        let item = self.item_mut(id).unwrap();
        patched(item, patch, page);
        let item = item.clone();
        self.share(&item);
        self.changed(id);
        Ok(item)
    }

    /// What a text, timeline or character says.
    pub(super) fn rewrite(&mut self, item: &Item, text: &str) -> Result<()> {
        let old = self.read_text(item);
        let path = self.root.join(&item.file);
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, text)?;
        move_to(&tmp, &path)?;
        self.changes.files.push(Effect::Wrote(item.file.clone(), old.clone()));
        let places: Vec<Item> = self.places(&item.file).cloned().collect();
        for i in &places {
            self.changes.before_text(i, old.clone());
        }
        self.forget(&item.file);
        Ok(())
    }

    fn place_in_zone(&self, item: &Item, key: &str, patch: &mut ItemPatch) -> Result<()> {
        let text = self.text_of(item);
        if self.find_tag(key).is_some_and(|t| self.zone_tags(item, &text).contains(&t.id)) {
            return Ok(());
        }
        let w = patch.w.unwrap_or(item.w);
        let place = Place { x: patch.x, y: patch.y, page: patch.page.take(), zone: Some(key.to_string()), ..Default::default() };
        let at = self.resolve_but(place, (w, Item { w, ..item.clone() }.rough_height(&text)), &|i| i.id == item.id)?;
        (patch.x, patch.y, patch.page) = (at.x, at.y, at.page);
        Ok(())
    }

    fn known_tags(&self, tags: Vec<String>) -> Vec<String> {
        let mut seen = HashSet::new();
        tags.into_iter().filter(|t| self.index.tags.iter().any(|d| &d.id == t) && seen.insert(t.clone())).collect()
    }

    fn share(&mut self, from: &Item) {
        let others: Vec<String> = self.others(from).map(|i| i.id.clone()).collect();
        for id in others {
            let i = self.item_mut(&id).unwrap();
            *i = Item { id: i.id.clone(), n: i.n, page: i.page.clone(), x: i.x, y: i.y, w: i.w, z: i.z, font: i.font, ..from.clone() };
        }
    }

    fn page_without(&self, item: &Item, key: &str) -> Result<String> {
        let page = self.page_named(key).map_err(|e| Error::invalid(e.msg))?;
        if self.others(item).any(|i| i.page == page.id) {
            return Err(Error::invalid(format!("it's already on the page \"{}\"", page.name)));
        }
        Ok(page.id.clone())
    }

    pub fn show_on_page(&mut self, id: &str, place: Place) -> Result<Item> {
        let item = self.find_item(id)?.clone();
        let w = place.w.unwrap_or(item.w).max(20.0);
        let text = self.text_of(&item);
        let place = self.resolve_place(place, w, Item { w, ..item.clone() }.rough_height(&text))?;
        let page = self.page_without(&item, place.page.as_deref().ok_or_else(|| Error::invalid("say which page to show it on"))?)?;
        if page == item.page {
            return Err(Error::invalid("it's already on that page"));
        }
        let (x, y) = self.place(&place, &page);
        let font = font_size(place.font).or(item.font);
        let new = Item { id: self.new_id(), n: self.next_n(), page, x, y, w, z: self.next_z(), font, ..item };
        self.push(new.clone());
        Ok(new)
    }

    pub fn delete(&mut self, id: &str) -> Result<Deleted> {
        let id = self.find_item(id)?.id.clone();
        Ok(self.delete_all(&HashSet::from([id]))?.remove(0))
    }

    /// Those that couldn't be deleted stay on the board, with all after them.
    pub fn delete_all(&mut self, ids: &HashSet<String>) -> Result<Vec<Deleted>> {
        for i in ids.iter().filter_map(|id| self.item(id)).filter(|i| i.kind.is_words()).cloned().collect::<Vec<_>>() {
            let text = self.kept_text(&i);
            self.changes.before_text(&i, text);
        }
        let mut left = self.remove_where(|i| ids.contains(&i.id)).into_iter();
        let (mut out, mut elsewhere) = (vec![], HashMap::new());
        while let Some(item) = left.next() {
            let other = self.places(&item.file).next().map(|i| i.id.clone());
            let trashed = match other {
                Some(other) => { elsewhere.insert(item.id.clone(), other); None }
                None => match self.throw_away(&item) {
                    Ok(trashed) => trashed,
                    Err(e) => {
                        for i in std::iter::once(item).chain(left) {
                            self.push(i);
                        }
                        self.retarget(&elsewhere);
                        return Err(e);
                    }
                },
            };
            out.push(Deleted { item, trashed });
        }
        self.retarget(&elsewhere);
        Ok(out)
    }

    /// What was made from or as an item that's gone is now said to be another place of it.
    fn retarget(&mut self, to: &HashMap<String, String>) {
        if to.is_empty() {
            return;
        }
        let swap = |g: &mut super::Generation| {
            let mut any = false;
            for id in g.item.iter_mut().chain(g.references.iter_mut().filter_map(|r| r.item.as_mut())) {
                if let Some(other) = to.get(id) {
                    *id = other.clone();
                    any = true;
                }
            }
            any
        };
        let in_log = self.index.generations.iter_mut().fold(false, |any, g| swap(g) | any);
        let on_items: Vec<String> = self.index.items.iter_mut()
            .filter_map(|i| i.generation.as_mut().is_some_and(swap).then(|| i.id.clone())).collect();
        if in_log {
            self.changed_board();
        }
        for id in on_items {
            self.changed(&id);
        }
    }

    pub fn restore(&mut self, mut item: Item, trashed: Option<&str>) -> Result<Item> {
        if self.item(&item.id).is_some() {
            return Err(Error::invalid("that item is already on the board"));
        }
        let dir = item.kind.dir();
        let name = Path::new(&item.file).file_name().ok_or_else(|| Error::invalid("bad file name"))?.to_string_lossy().into_owned();
        let other = self.places(&item.file).next().cloned();
        if let Some(t) = trashed {
            let p = Path::new(&name);
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let dest = unique_path(&self.root.join(dir), &stem, &ext_of(p).unwrap_or_default());
            self.take_back(&item, t, &dest)?;
            item.file = relative(dir, &dest);
            self.forget(&item.file);
        } else if !self.root.join(dir).join(&name).is_file() {
            return Err(Error::not_found("the item's file is missing"));
        } else if item.file != format!("{dir}/{name}") {
            item.file = format!("{dir}/{name}");
            return self.restore(item, None);
        } else if let Some(now) = other {
            // It stayed on another page, and may have been changed there since.
            if now.added != item.added {
                return Err(Error::not_found("the item's file is missing"));
            }
            item = Item { id: item.id, n: item.n, page: item.page, x: item.x, y: item.y, w: item.w, z: item.z, font: item.font, ..now };
        }
        item.tags = self.known_tags(std::mem::take(&mut item.tags));
        item.n = self.number_for(item.n);
        item.w = item.w.max(20.0);
        item.font = font_size(item.font);
        if !self.index.pages.iter().any(|p| p.id == item.page) {
            item.page = self.index.pages[0].id.clone();
        }
        self.push(item.clone());
        Ok(item)
    }

    pub fn sound_without_wave(&self) -> Option<String> {
        self.index.items.iter().find(|i| i.kind == Kind::Audio && i.wave.is_none()).map(|i| i.file.clone())
    }

    pub fn set_sound(&mut self, file: &str, seconds: Option<f64>, wave: Vec<u8>) {
        let ids: Vec<String> = self.places(file).map(|i| i.id.clone()).collect();
        for id in &ids {
            let item = self.item_mut(id).unwrap();
            (item.seconds, item.wave) = (seconds.or(item.seconds), Some(wave.clone()));
            self.changed(id);
        }
    }

    pub fn set_seconds(&mut self, file: &str, seconds: f64) {
        let ids: Vec<String> = self.places(file).filter(|i| i.seconds.is_none()).map(|i| i.id.clone()).collect();
        for id in &ids {
            self.item_mut(id).unwrap().seconds = Some(seconds);
            self.changed(id);
        }
    }

    pub fn wants_frames(&self) -> bool {
        self.index.items.iter().any(|i| i.kind == Kind::Video && i.frames.is_none())
    }

    pub fn needs_frames(&self, busy: &HashSet<String>) -> Option<String> {
        self.index.items.iter()
            .filter(|i| i.kind == Kind::Video && i.frames.is_none() && !busy.contains(&i.file) && self.root.join(&i.file).is_file())
            .max_by_key(|i| (i.added, i.id.clone()))
            .map(|i| i.file.clone())
    }

    pub fn set_frames(&mut self, file: &str, frames: Vec<Keyframe>, poster: Option<String>) {
        let ids: Vec<String> = self.places(file).map(|i| i.id.clone()).collect();
        for id in &ids {
            let root = self.root.clone();
            let item = self.item_mut(id).unwrap();
            item.frames = Some(frames.clone());
            if poster.is_some() {
                if let Some(old) = item.poster.as_ref().filter(|p| p.starts_with(POSTERS_DIR)) {
                    let _ = fs::remove_file(root.join(old));
                }
                item.poster = poster.clone();
            }
            self.changed(id);
        }
    }

    pub fn set_poster(&mut self, id: &str, jpeg: &[u8]) -> Result<Item> {
        let item = self.item(id).ok_or_else(|| Error::not_found(format!("there's no item \"{id}\"")))?;
        if item.kind != Kind::Video || sniff_image(jpeg) != Some("jpg") {
            return Err(Error::invalid("a poster is a JPEG, for a video"));
        }
        // Several open pages may send one: the first is enough.
        if item.poster.as_ref().is_some_and(|p| self.root.join(p).is_file()) {
            return Ok(item.clone());
        }
        fs::create_dir_all(self.root.join(POSTERS_DIR))?;
        let rel = format!("{POSTERS_DIR}/{}.jpg", sanitize(&item.id, "video"));
        fs::write(self.root.join(&rel), jpeg)?;
        let item = self.item_mut(id).unwrap();
        item.poster = Some(rel);
        let item = item.clone();
        self.share(&item);
        self.changed(id);
        Ok(item)
    }
}

fn patched(item: &mut Item, patch: ItemPatch, page: Option<String>) {
    if let Some(v) = patch.x { item.x = v; }
    if let Some(v) = patch.y { item.y = v; }
    if let Some(v) = patch.w { item.w = v.max(20.0); }
    if let Some(v) = patch.z { item.z = v; }
    if let Some(v) = patch.font { item.font = font_size(Some(v)); }
    if let Some(v) = patch.caption { item.caption = v.trim().to_string(); }
    if let Some(p) = patch.priority { item.priority = p; }
    if let Some(page) = page { item.page = page; }
    if let Some(tags) = patch.tags { item.tags = tags; }
}
