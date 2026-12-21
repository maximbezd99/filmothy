//! Adding, changing and removing items, and showing one thing on several pages.

use super::names::{relative, unique_path};
use super::{Board, Deleted, Item, ItemPatch, Keyframe, Kind, POSTERS_DIR, Place, TEXTS_DIR, TRASH_DIR, resolve_in, sanitize, text_height};
use crate::error::{Error, Result};
use crate::media::{mp4::video_info, sniff::{ext_of, sniff_audio, sniff_image, sniff_video}};
use std::{collections::HashSet, fs, path::Path};

/// A font size as it's kept: none for the default, else 6 to 400 px.
fn font_size(f: Option<f64>) -> Option<f64> {
    f.filter(|f| *f > 0.0).map(|f| f.clamp(6.0, 400.0))
}

impl Board {
    /// Add an image, a video or a sound (which one is told from the bytes).
    pub fn add_media(&mut self, bytes: &[u8], name_hint: &str, place: Place, source: Option<String>) -> Result<Item> {
        let (kind, ext) = sniff_image(bytes).map(|e| (Kind::Image, e))
            .or_else(|| sniff_video(bytes).map(|e| (Kind::Video, e)))
            .or_else(|| sniff_audio(bytes).map(|e| (Kind::Audio, e)))
            .ok_or_else(|| Error::new(crate::error::Kind::Unreadable, "that file is not a supported image, video or sound"))?;
        let stem = Path::new(name_hint).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.page_for(place.page.as_deref())?;   // (it exists)
        let fallback = match kind { Kind::Video => "video", Kind::Audio => "sound", _ => "image" };
        let dest = unique_path(&self.root.join(kind.dir()), &sanitize(&stem, fallback), ext);
        let file = relative(kind.dir(), &dest);
        self.forget(&file);
        fs::write(&dest, bytes)?;
        let (size, seconds) = if kind == Kind::Video {
            let v = video_info(&dest);
            (v.map(|v| (v.width, v.height)), v.and_then(|v| v.seconds))
        } else if kind == Kind::Image {
            (imagesize::blob_size(bytes).ok().map(|s| (s.width as u32, s.height as u32)), None)
        } else {
            (None, None)   // (a sound's length is found by the app: see `set_sound`)
        };
        let w = place.w.unwrap_or(kind.default_width()).max(20.0);
        let h = if kind == Kind::Audio { super::AUDIO_HEIGHT } else { size.map_or(w, |(iw, ih)| w * ih as f64 / iw.max(1) as f64) };
        let place = self.settle(place, w, h).inspect_err(|_| { let _ = fs::remove_file(&dest); })?;
        let page = self.page_for(place.page.as_deref())?;
        let at = self.place(&place, &page);
        let (id, z) = (self.new_id(), self.next_z());
        let mut item = Item::new(id, kind, file, at, w, z, page);
        item.caption = place.caption.unwrap_or_default().trim().to_string();
        item.source = source;
        (item.iw, item.ih, item.seconds) = (size.map(|s| s.0), size.map(|s| s.1), seconds);
        self.push(item.clone());
        Ok(item)
    }

    /// Add a video file that's in the board's folder already (a timeline
    /// rendered): it's moved into videos/.
    pub fn adopt_video(&mut self, src: &Path, name: &str, place: Place) -> Result<Item> {
        let dest = unique_path(&self.root.join(Kind::Video.dir()), &sanitize(&name.to_lowercase(), "video"), "mp4");
        let file = relative(Kind::Video.dir(), &dest);
        let info = video_info(src);
        let w = place.w.unwrap_or(Kind::Video.default_width()).max(20.0);
        let page = self.page_for(place.page.as_deref())?;
        self.forget(&file);
        fs::rename(src, &dest)?;
        let at = self.place(&place, &page);
        let (id, z) = (self.new_id(), self.next_z());
        let mut item = Item::new(id, Kind::Video, file, at, w, z, page);
        item.caption = place.caption.unwrap_or_default().trim().to_string();
        (item.iw, item.ih, item.seconds) = (info.map(|v| v.width), info.map(|v| v.height), info.and_then(|v| v.seconds));
        self.push(item.clone());
        Ok(item)
    }

    pub fn add_text(&mut self, text: &str, place: Place) -> Result<Item> {
        let w = place.w.unwrap_or(Kind::Text.default_width()).max(20.0);
        let font = font_size(place.font);
        let place = self.settle(place, w, text_height(text, font.unwrap_or(28.0), w))?;
        let page = self.page_for(place.page.as_deref())?;
        let words: Vec<&str> = text.split_whitespace().take(6).collect();
        let stem = sanitize(&words.join("-").to_lowercase(), "note");
        let dest = unique_path(&self.root.join(TEXTS_DIR), &stem, "md");
        let file = relative(TEXTS_DIR, &dest);
        self.forget(&file);
        fs::write(&dest, text)?;
        let at = self.place(&place, &page);
        let (id, z) = (self.new_id(), self.next_z());
        let mut item = Item::new(id, Kind::Text, file, at, w, z, page);
        item.font = font;
        self.push(item.clone());
        Ok(item)
    }

    /// Move, resize or edit an item: only what `patch` gives changes.
    pub fn update(&mut self, id: &str, mut patch: ItemPatch) -> Result<Item> {
        let now = self.item(id).ok_or_else(|| Error::not_found("no such item"))?.clone();
        if let Some(key) = patch.zone.take() {
            self.place_in_zone(&now, &key, &mut patch)?;
        }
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
            fs::write(self.root.join(&now.file), text)?;
            self.forget(&now.file);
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

    /// `patch` with a free spot in the zone `key` filled in, unless the item's in it already.
    fn place_in_zone(&self, item: &Item, key: &str, patch: &mut ItemPatch) -> Result<()> {
        let text = self.text_of(item);
        if self.find_tag(key).is_some_and(|t| self.zone_tags(item, &text).contains(&t.id)) {
            return Ok(());
        }
        let w = patch.w.unwrap_or(item.w);
        let place = Place { x: patch.x, y: patch.y, page: patch.page.take(), zone: Some(key.to_string()), ..Default::default() };
        let at = self.settle(place, w, Item { w, ..item.clone() }.rough_height(&text))?;
        (patch.x, patch.y, patch.page) = (at.x, at.y, at.page);
        Ok(())
    }

    /// Of `tags`, the board's own, once each.
    fn known_tags(&self, tags: Vec<String>) -> Vec<String> {
        let mut seen = HashSet::new();
        tags.into_iter().filter(|t| self.index.tags.iter().any(|d| &d.id == t) && seen.insert(t.clone())).collect()
    }

    /// Give an item's other places everything that isn't about the place itself.
    fn share(&mut self, from: &Item) {
        let others: Vec<String> = self.others(from).map(|i| i.id.clone()).collect();
        for id in others {
            let i = self.item_mut(&id).unwrap();
            *i = Item { id: i.id.clone(), page: i.page.clone(), x: i.x, y: i.y, w: i.w, z: i.z, font: i.font, ..from.clone() };
        }
    }

    /// The id of a page for this item, which mustn't be there already under another id.
    fn page_without(&self, item: &Item, key: &str) -> Result<String> {
        let page = self.find_page(key).ok_or_else(|| Error::invalid(format!("there's no page called \"{}\"", key.trim())))?;
        if self.others(item).any(|i| i.page == page.id) {
            return Err(Error::invalid(format!("it's already on the page \"{}\"", page.name)));
        }
        Ok(page.id.clone())
    }

    /// Show an item on one more page. Nothing is copied: the new item has the
    /// same file, and its own place and size.
    pub fn show_on_page(&mut self, id: &str, place: Place) -> Result<Item> {
        let item = self.item(id).ok_or_else(|| Error::not_found("no such item"))?.clone();
        let w = place.w.unwrap_or(item.w).max(20.0);
        let text = self.text_of(&item);
        let place = self.settle(place, w, Item { w, ..item.clone() }.rough_height(&text))?;
        let page = self.page_without(&item, place.page.as_deref().ok_or_else(|| Error::invalid("say which page to show it on"))?)?;
        if page == item.page {
            return Err(Error::invalid("it's already on that page"));
        }
        let (x, y) = self.place(&place, &page);
        let font = font_size(place.font).or(item.font);
        let new = Item { id: self.new_id(), page, x, y, w, z: self.next_z(), font, ..item };
        self.push(new.clone());
        Ok(new)
    }

    /// Remove an item. Its file is moved to .trash/ rather than deleted, and
    /// stays where it is while the item is on another page too.
    pub fn delete(&mut self, id: &str) -> Result<Deleted> {
        let item = self.remove_where(|i| i.id == id).pop().ok_or_else(|| Error::not_found("no such item"))?;
        let other = self.places(&item.file).next().map(|i| i.id.clone());
        match other {
            // What was made with it, or is it, is still on the board: there.
            Some(other) => self.retarget(&item.id, &other),
            None => {
                let trashed = self.trash(&item.file)?;
                return Ok(Deleted { item, trashed });
            }
        }
        Ok(Deleted { item, trashed: None })
    }

    /// Generation records that name item `from` name `to` instead.
    fn retarget(&mut self, from: &str, to: &str) {
        let swap = |g: &mut super::Generation| {
            let mut any = false;
            for id in g.item.iter_mut().chain(g.references.iter_mut().filter_map(|r| r.item.as_mut())) {
                if id == from {
                    *id = to.to_string();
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

    /// Move a file to .trash/. -> its place there, if it was there to move.
    fn trash(&mut self, rel: &str) -> Result<Option<String>> {
        let src = self.root.join(rel);
        if !src.is_file() {
            return Ok(None);
        }
        let trash = self.root.join(TRASH_DIR);
        fs::create_dir_all(&trash)?;
        let stem = src.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let dest = unique_path(&trash, &stem, &ext_of(&src).unwrap_or_default());
        fs::rename(&src, &dest)?;
        self.forget(rel);
        Ok(Some(relative(TRASH_DIR, &dest)))
    }

    /// Put back a removed item (for undo): its file comes back from .trash/.
    pub fn restore(&mut self, mut item: Item, trashed: Option<&str>) -> Result<Item> {
        if self.item(&item.id).is_some() {
            return Err(Error::invalid("that item is already on the board"));
        }
        let dir = item.kind.dir();
        let name = Path::new(&item.file).file_name().ok_or_else(|| Error::invalid("bad file name"))?.to_string_lossy().into_owned();
        let other = self.places(&item.file).next().cloned();
        if let Some(t) = trashed {
            let src = resolve_in(&self.root, t).filter(|p| p.starts_with(self.root.join(TRASH_DIR)) && p.is_file())
                .ok_or_else(|| Error::not_found("the removed file is no longer in .trash"))?;
            let p = Path::new(&name);
            let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let dest = unique_path(&self.root.join(dir), &stem, &ext_of(p).unwrap_or_default());
            fs::rename(&src, &dest)?;
            item.file = relative(dir, &dest);
            self.forget(&item.file);
        } else if !self.root.join(dir).join(&name).is_file() {
            return Err(Error::not_found("the item's file is missing"));
        } else if item.file != format!("{dir}/{name}") {
            // (the file that's there is the one looked at)
            item.file = format!("{dir}/{name}");
            return self.restore(item, None);
        } else if let Some(now) = other {
            // It stayed on another page, and may have been changed there since.
            if now.added != item.added {
                return Err(Error::not_found("the item's file is missing"));
            }
            item = Item { id: item.id, page: item.page, x: item.x, y: item.y, w: item.w, z: item.z, font: item.font, ..now };
        }
        // (as everything else on the board: see `add_*` and `update`)
        item.tags = self.known_tags(std::mem::take(&mut item.tags));
        item.w = item.w.max(20.0);
        item.font = font_size(item.font);
        if !self.index.pages.iter().any(|p| p.id == item.page) {
            item.page = self.index.pages[0].id.clone();
        }
        self.push(item.clone());
        Ok(item)
    }

    // ---------- sounds ----------

    /// Sounds whose length and waveform aren't known yet: their files.
    pub fn sounds_unheard(&self) -> Vec<String> {
        let mut files: Vec<String> = self.index.items.iter().filter(|i| i.kind == Kind::Audio && i.wave.is_none()).map(|i| i.file.clone()).collect();
        files.dedup();
        files
    }

    /// Keep a sound's length and waveform, on every item showing it.
    pub fn set_sound(&mut self, file: &str, seconds: Option<f64>, wave: Vec<u8>) {
        let ids: Vec<String> = self.places(file).map(|i| i.id.clone()).collect();
        for id in &ids {
            let item = self.item_mut(id).unwrap();
            (item.seconds, item.wave) = (seconds.or(item.seconds), Some(wave.clone()));
            self.changed(id);
        }
    }

    // ---------- videos' stills ----------

    /// Whether a video has no keyframes yet (`needs_frames` finds which).
    pub fn wants_frames(&self) -> bool {
        self.index.items.iter().any(|i| i.kind == Kind::Video && i.frames.is_none())
    }

    /// A video that has no keyframes yet (the newest first): its file.
    /// (Other than those in `busy`.)
    pub fn needs_frames(&self, busy: &HashSet<String>) -> Option<String> {
        self.index.items.iter()
            .filter(|i| i.kind == Kind::Video && i.frames.is_none() && !busy.contains(&i.file) && self.root.join(&i.file).is_file())
            .max_by_key(|i| (i.added, i.id.clone()))
            .map(|i| i.file.clone())
    }

    /// Keep the keyframes taken from a video file, on every item showing it.
    /// `poster` (one of them) becomes the poster, in place of one a browser
    /// made. With none, a browser will make one.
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

    /// Keep a still of a video, made by the browser.
    pub fn set_poster(&mut self, id: &str, jpeg: &[u8]) -> Result<Item> {
        let item = self.item(id).ok_or_else(|| Error::not_found("no such item"))?;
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

/// `item` with what `patch` gives (tags already checked), on `page` if given.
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
