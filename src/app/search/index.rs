//! What an item is searched by (its pictures, or what it says), and turning
//! those into vectors.

use super::store::Store;
use crate::board::{Board, Item, Keyframe, Kind};
use crate::openrouter::{Client, embed::Failed};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// Pictures are sent at most this big (the model sees them the same at any size).
const MAX_EDGE: u32 = 1024;


/// A text's key: what it says.
fn text_key(text: &str) -> String {
    let h = Sha256::digest(text.trim().as_bytes());
    format!("t:{}", h.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
}

/// What's turned into vectors for an item: pictures (by file) or a text.
pub enum Source {
    Picture(String),
    Text(Arc<str>),
}

/// An item's pictures, with the time in the video of each keyframe.
pub fn pictures(it: &Item) -> impl Iterator<Item = (&str, Option<f64>)> {
    let (frames, poster): (&[Keyframe], Option<&String>) = match (it.kind, &it.frames) {
        (Kind::Image, _) => (&[], Some(&it.file)),
        (Kind::Video, Some(f)) if !f.is_empty() => (f, None),
        // (one the server can't read: the still a browser made)
        (Kind::Video, Some(_)) => (&[], it.poster.as_ref()),
        // (its keyframes are coming; texts have none)
        _ => (&[], None),
    };
    frames.iter().map(|k| (k.file.as_str(), Some(k.t))).chain(poster.map(|p| (p.as_str(), None)))
}

/// A picture's key, in `buf`.
fn picture_key<'a>(buf: &'a mut String, file: &str) -> &'a str {
    buf.clear();
    buf.push_str("f:");
    buf.push_str(file);
    buf
}

/// Keys of the texts on the board, by file, with the text each is the key of:
/// kept, so that neither looking for what's new nor a search hashes every text.
#[derive(Default)]
pub struct TextKeys {
    root: PathBuf,
    keys: HashMap<String, (Arc<str>, String)>,
}

/// `f` with the keys of the board's texts, by file (empty texts have none).
pub fn with_text_keys<T>(kept: &Mutex<TextKeys>, b: &Board, f: impl FnOnce(&HashMap<String, (Arc<str>, String)>) -> T) -> T {
    let mut k = kept.lock().unwrap();
    if k.root != b.root() {
        *k = TextKeys { root: b.root().to_path_buf(), keys: HashMap::new() };
    }
    let mut texts = 0;
    for it in b.items().iter().filter(|i| i.kind == Kind::Text) {
        let text = b.kept_text(it);
        if text.trim().is_empty() {
            k.keys.remove(&it.file);
            continue;
        }
        texts += 1;
        match k.keys.get_mut(&it.file) {
            Some((t, _)) if Arc::ptr_eq(t, &text) => {}
            Some(e) => *e = (text.clone(), text_key(&text)),
            None => { k.keys.insert(it.file.clone(), (text.clone(), text_key(&text))); }
        }
    }
    // (texts that are gone: a file may have several items, so count files)
    if k.keys.len() > texts {
        let on: HashSet<&str> = b.items().iter().filter(|i| i.kind == Kind::Text).map(|i| i.file.as_str()).collect();
        k.keys.retain(|f, _| on.contains(f.as_str()));
    }
    f(&k.keys)
}

/// What's to be sent: pictures and texts that have no vector yet (and
/// haven't failed). Looks at the items `only` names, or at all of them.
pub fn wanted(kept: &Mutex<TextKeys>, b: &Board, st: &Store, failed: &HashSet<String>, only: Option<&HashSet<String>>) -> Vec<(String, Source)> {
    let mut out = Wanted { st, failed, out: vec![], seen: HashSet::new(), buf: String::new() };
    match only {
        None => with_text_keys(kept, b, |texts| {
            for it in b.items() {
                out.add(it, || texts.get(&it.file).cloned());
            }
        }),
        // (a few: their texts' keys made here, without looking at the others)
        Some(ids) => {
            for it in ids.iter().filter_map(|id| b.item(id)) {
                out.add(it, || Some(b.kept_text(it)).filter(|t| !t.trim().is_empty()).map(|t| { let k = text_key(&t); (t, k) }));
            }
        }
    }
    out.out
}

/// What `wanted` has found so far.
struct Wanted<'a> {
    st: &'a Store,
    failed: &'a HashSet<String>,
    out: Vec<(String, Source)>,
    seen: HashSet<String>,
    buf: String,
}

impl Wanted<'_> {
    /// An item's pictures, or its text (with its key), if they're new.
    fn add(&mut self, it: &Item, text: impl FnOnce() -> Option<(Arc<str>, String)>) {
        let new = |k: &str| !self.st.at.contains_key(k) && !self.failed.contains(k);
        if it.kind == Kind::Text {
            if let Some((text, key)) = text() {
                if new(&key) && self.seen.insert(key.clone()) {
                    self.out.push((key, Source::Text(text)));
                }
            }
        }
        for (file, _) in pictures(it) {
            let key = picture_key(&mut self.buf, file);
            if new(key) && self.seen.insert(key.to_string()) {
                self.out.push((key.to_string(), Source::Picture(file.to_string())));
            }
        }
    }
}

/// A picture as the model is sent it: a JPEG no bigger than MAX_EDGE (a small
/// enough JPEG, like a keyframe, as it is).
fn picture_input(path: &Path) -> Result<Value, Failed> {
    let fail = |msg: String| Failed { stop: false, msg };
    let bytes = fs::read(path).map_err(|e| fail(e.to_string()))?;
    let as_is = bytes.starts_with(&[0xff, 0xd8]) && bytes.len() <= 400_000
        && imagesize::blob_size(&bytes).is_ok_and(|d| d.width.max(d.height) <= 1280);
    let jpeg = if as_is {
        bytes
    } else {
        let img = image::load_from_memory(&bytes).map_err(|e| fail(format!("can't read the picture: {e}")))?;
        let img = if img.width().max(img.height()) > MAX_EDGE { img.thumbnail(MAX_EDGE, MAX_EDGE) } else { img };
        let mut jpeg = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
            .encode_image(&img.to_rgb8())
            .map_err(|e| fail(e.to_string()))?;
        jpeg
    };
    Ok(json!({ "content": [{ "type": "image_url", "image_url": { "url": format!("data:image/jpeg;base64,{}", B64.encode(&jpeg)) } }] }))
}

/// Vectors for a batch: one request, or if that's turned down (one picture it
/// can't take), one request each, so only that one is left out.
pub async fn embed_batch(or: Client, key: String, root: PathBuf, batch: Vec<(String, Source)>) -> Vec<(String, Result<Vec<f32>, Failed>)> {
    let mut out = vec![];
    let mut ready = vec![];
    for (k, src) in batch {
        let input = match src {
            Source::Text(t) => Ok(Value::String(t.to_string())),
            Source::Picture(f) => {
                let path = root.join(f);
                tokio::task::spawn_blocking(move || picture_input(&path)).await
                    .unwrap_or_else(|_| Err(Failed { stop: false, msg: "stopped".into() }))
            }
        };
        match input {
            Ok(v) => ready.push((k, v)),
            Err(e) => out.push((k, Err(e))),
        }
    }
    if ready.is_empty() {
        return out;
    }
    let (keys, inputs): (Vec<String>, Vec<Value>) = ready.into_iter().unzip();
    match or.embed(&key, inputs.clone()).await {
        Ok(vs) => out.extend(keys.into_iter().zip(vs.into_iter().map(Ok))),
        Err(e) if e.stop || keys.len() == 1 => out.extend(keys.into_iter().map(|k| (k, Err(Failed { stop: e.stop, msg: e.msg.clone() })))),
        Err(_) => {
            for (k, input) in keys.into_iter().zip(inputs) {
                let v = or.embed(&key, vec![input]).await.map(|mut v| v.remove(0));
                let stop = matches!(&v, Err(Failed { stop: true, .. }));
                out.push((k, v));
                if stop {
                    break;
                }
            }
        }
    }
    out
}
