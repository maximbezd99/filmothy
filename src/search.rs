//! Search: finds items on the open board by what they show or say.
//!
//! Every image, every keyframe of a video and every text gets a vector from an
//! embedding model (Gemini Embedding 2, through OpenRouter) that puts pictures
//! and words about the same thing close together. A search turns its words into
//! a vector too, and the items whose vectors are closest come first. A video
//! counts as its closest keyframe, which also says where in it the match is.
//!
//! The vectors are kept in the board folder (`.search/`), one file per model,
//! added to as new things come: nothing is sent twice. Pictures are known by
//! their file (a board's files don't change), texts by what they say.
//!
//! Measured on a real board (251 videos, 40 searches): the right video first
//! 85% of the time, in the first five 93–97%. A board's worth of pictures costs
//! about $0.12 per thousand.

use crate::board::{Board, Item, Kind, Priority};
use crate::generate::{api, require_key};
use crate::ops::{ApiError, OpResult, Shared};
use axum::http::StatusCode;
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use half::f16;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
use utoipa::ToSchema;

pub const MODEL: &str = "google/gemini-embedding-2";
/// Numbers kept of each vector (of 3,072): searches are as good with these
/// (measured), at a quarter of the room.
const DIMS: usize = 768;
pub const DIR: &str = ".search";
const STORE: &str = "gemini-embedding-2-768.vec";
const MAGIC: &[u8; 6] = b"MBVEC\x01";
/// Requests to OpenRouter at once…
const AT_ONCE: usize = 32;
/// …each with this many pictures or texts (16 pictures: ~1.3 s, one: ~0.8 s).
const BATCH: usize = 16;
/// Pictures are sent at most this big (the model sees them the same at any size).
const MAX_EDGE: u32 = 1024;

// ---------- the vectors kept ----------

/// The vectors of one board, all in memory (768 half-precision numbers each:
/// 1.5 KB, so 100,000 of them take 150 MB).
pub(crate) struct Store {
    root: PathBuf,
    pub(crate) at: HashMap<String, usize>,
    vecs: Vec<f16>,
}

impl Store {
    pub(crate) fn path(root: &Path) -> PathBuf {
        root.join(DIR).join(STORE)
    }

    /// Read the board's vectors (none yet: an empty store). A record cut short
    /// (the app stopped while writing it) is left out.
    pub(crate) fn load(root: &Path) -> Store {
        let mut s = Store { root: root.to_path_buf(), at: HashMap::new(), vecs: vec![] };
        let Ok(bytes) = fs::read(Self::path(root)) else { return s };
        if bytes.len() < MAGIC.len() + 2 || &bytes[..MAGIC.len()] != MAGIC || u16::from_le_bytes([bytes[6], bytes[7]]) as usize != DIMS {
            eprintln!("Search: {} isn't a store of {DIMS}-number vectors; starting over", Self::path(root).display());
            // (else what's added would follow what can't be read)
            let _ = fs::remove_file(Self::path(root));
            return s;
        }
        let mut p = MAGIC.len() + 2;
        while p + 2 <= bytes.len() {
            let n = u16::from_le_bytes([bytes[p], bytes[p + 1]]) as usize;
            let end = p + 2 + n + DIMS * 2;
            if end > bytes.len() {
                break;
            }
            let key = String::from_utf8_lossy(&bytes[p + 2..p + 2 + n]).into_owned();
            let v = bytes[p + 2 + n..end].chunks_exact(2).map(|b| f16::from_le_bytes([b[0], b[1]]));
            s.put(key, v);
            p = end;
        }
        if p < bytes.len() {
            // A vector cut short (the app stopped while writing it): what's
            // added goes where it began, or nothing after it could be read.
            let _ = fs::OpenOptions::new().write(true).open(Self::path(root)).and_then(|f| f.set_len(p as u64));
        }
        s
    }

    fn put(&mut self, key: String, v: impl Iterator<Item = f16>) {
        match self.at.get(&key) {
            Some(&i) => self.vecs.splice(i * DIMS..(i + 1) * DIMS, v).for_each(drop),
            None => {
                self.at.insert(key, self.vecs.len() / DIMS);
                self.vecs.extend(v);
            }
        }
    }

    /// Keep a vector, on disk too.
    pub(crate) fn add(&mut self, key: &str, v: &[f32]) -> io::Result<()> {
        let path = Self::path(&self.root);
        // (only inside the board's folder: one deleted meanwhile isn't made again)
        match fs::create_dir(path.parent().unwrap()) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let new = !path.exists();
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&path)?;
        let mut rec = Vec::with_capacity(8 + 2 + key.len() + DIMS * 2);
        if new {
            rec.extend_from_slice(MAGIC);
            rec.extend_from_slice(&(DIMS as u16).to_le_bytes());
        }
        rec.extend_from_slice(&(key.len() as u16).to_le_bytes());
        rec.extend_from_slice(key.as_bytes());
        let half: Vec<f16> = v.iter().map(|&x| f16::from_f32(x)).collect();
        for x in &half {
            rec.extend_from_slice(&x.to_le_bytes());
        }
        f.write_all(&rec)?;
        self.put(key.to_string(), half.into_iter());
        Ok(())
    }

    /// How close a kept vector is to `q` (cosine: both are of length 1).
    fn score(&self, key: &str, q: &[f32]) -> Option<f32> {
        let i = *self.at.get(key)?;
        Some(self.vecs[i * DIMS..(i + 1) * DIMS].iter().zip(q).map(|(a, b)| a.to_f32() * b).sum())
    }
}

/// The open board's store (loaded when first needed).
static STORE_OF: Mutex<Option<Store>> = Mutex::new(None);

fn with_store<T>(root: &Path, f: impl FnOnce(&mut Store) -> T) -> T {
    let mut s = STORE_OF.lock().unwrap();
    if s.as_ref().is_none_or(|s| s.root != root) {
        *s = Some(Store::load(root));
    }
    f(s.as_mut().unwrap())
}

// ---------- what an item is searched by ----------

/// A text's key: what it says.
fn text_key(text: &str) -> String {
    let h = Sha256::digest(text.trim().as_bytes());
    format!("t:{}", h.iter().take(16).map(|b| format!("{b:02x}")).collect::<String>())
}

/// What's turned into vectors for an item: pictures (by file) or a text.
enum Source {
    Picture(String),
    Text(Arc<str>),
}

/// An item's pictures, with the time in the video of each keyframe.
fn pictures(it: &Item) -> impl Iterator<Item = (&str, Option<f64>)> {
    let (frames, poster): (&[crate::frames::Keyframe], Option<&String>) = match (it.kind, &it.frames) {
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
struct TextKeys {
    root: PathBuf,
    keys: HashMap<String, (Arc<str>, String)>,
}
static TEXT_KEYS: Mutex<Option<TextKeys>> = Mutex::new(None);

/// `f` with the keys of the board's texts, by file (empty texts have none).
fn with_text_keys<T>(b: &Board, f: impl FnOnce(&HashMap<String, (Arc<str>, String)>) -> T) -> T {
    let mut kept = TEXT_KEYS.lock().unwrap();
    let k = kept.get_or_insert_with(TextKeys::default);
    if k.root != b.root {
        *k = TextKeys { root: b.root.clone(), keys: HashMap::new() };
    }
    let mut texts = 0;
    for it in b.index.items.iter().filter(|i| i.kind == Kind::Text) {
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
        let on: HashSet<&str> = b.index.items.iter().filter(|i| i.kind == Kind::Text).map(|i| i.file.as_str()).collect();
        k.keys.retain(|f, _| on.contains(f.as_str()));
    }
    f(&k.keys)
}

/// What's on the board that isn't searchable yet (nor failed), with its key.
fn wanted(b: &Board, st: &Store, failed: &HashSet<String>) -> Vec<(String, Source)> {
    let new = |k: &str| !st.at.contains_key(k) && !failed.contains(k);
    let mut out = vec![];
    let mut seen = HashSet::new();
    let mut buf = String::new();
    with_text_keys(b, |texts| {
        for it in &b.index.items {
            if let Some((text, key)) = texts.get(&it.file).filter(|_| it.kind == Kind::Text) {
                if new(key) && seen.insert(key.clone()) {
                    out.push((key.clone(), Source::Text(text.clone())));
                }
            }
            for (file, _) in pictures(it) {
                let key = picture_key(&mut buf, file);
                if new(key) && seen.insert(key.to_string()) {
                    out.push((key.to_string(), Source::Picture(file.to_string())));
                }
            }
        }
    });
    out
}

// ---------- OpenRouter ----------

/// Why a vector couldn't be had: `stop` if no other will come either (the key
/// was turned down, no credit left).
struct Failed {
    stop: bool,
    msg: String,
}

/// Vectors for several inputs in one request (OpenRouter takes up to many at
/// once: 16 pictures take hardly longer than one).
async fn embed(http: &reqwest::Client, key: &str, inputs: Vec<Value>) -> Result<Vec<Vec<f32>>, Failed> {
    let n = inputs.len();
    let body = json!({ "model": MODEL, "input": inputs });
    let mut wait = 2;
    for attempt in 0..4 {
        let resp = http.post(format!("{}/embeddings", api())).bearer_auth(key).json(&body)
            .timeout(Duration::from_secs(120)).send().await;
        let again = match resp {
            Ok(r) => {
                let code = r.status().as_u16();
                let v: Value = r.json().await.unwrap_or(Value::Null);
                if (200..300).contains(&code) {
                    let mut out = vec![vec![]; n];
                    for (k, d) in v["data"].as_array().into_iter().flatten().enumerate() {
                        let i = d["index"].as_u64().map_or(k, |i| i as usize);
                        let mut e: Vec<f32> = d["embedding"].as_array().into_iter().flatten().take(DIMS).map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
                        let len = e.iter().map(|x| x * x).sum::<f32>().sqrt();
                        if i < n && e.len() == DIMS && len > 0.0 {
                            e.iter_mut().for_each(|x| *x /= len);
                            out[i] = e;
                        }
                    }
                    if out.iter().all(|e| !e.is_empty()) {
                        return Ok(out);
                    }
                    format!("OpenRouter sent no vectors: {}", v.to_string().chars().take(200).collect::<String>())
                } else {
                    let msg = v["error"]["message"].as_str().map(str::to_string).unwrap_or_else(|| format!("OpenRouter answered {code}"));
                    match code {
                        401 | 403 => return Err(Failed { stop: true, msg: "OpenRouter didn't accept the key".into() }),
                        402 => return Err(Failed { stop: true, msg: "no OpenRouter credit left".into() }),
                        400 | 404 | 413 | 422 => return Err(Failed { stop: false, msg }),
                        _ => msg,
                    }
                }
            }
            Err(e) => format!("couldn't reach OpenRouter: {e}"),
        };
        if attempt == 3 {
            return Err(Failed { stop: false, msg: again });
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait *= 3;
    }
    unreachable!()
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
async fn embed_batch(http: reqwest::Client, key: String, root: PathBuf, batch: Vec<(String, Source)>) -> Vec<(String, Result<Vec<f32>, Failed>)> {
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
    match embed(&http, &key, inputs.clone()).await {
        Ok(vs) => out.extend(keys.into_iter().zip(vs.into_iter().map(Ok))),
        Err(e) if e.stop || keys.len() == 1 => out.extend(keys.into_iter().map(|k| (k, Err(Failed { stop: e.stop, msg: e.msg.clone() })))),
        Err(_) => {
            for (k, input) in keys.into_iter().zip(inputs) {
                let v = embed(&http, &key, vec![input]).await.map(|mut v| v.remove(0));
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

// ---------- in the background ----------

static APP: OnceLock<Shared> = OnceLock::new();
static RUNNING: AtomicBool = AtomicBool::new(false);
static AGAIN: AtomicBool = AtomicBool::new(false);
/// The board revision everything was sent for (u64::MAX: none yet).
static DONE_REV: AtomicU64 = AtomicU64::new(u64::MAX);

/// How the vectors are coming along.
#[derive(Default, Clone)]
struct Progress {
    /// What stops them coming (no key, no credit).
    problem: Option<String>,
    /// Keys that couldn't be had this time (tried again when the app starts).
    failed: HashSet<String>,
    /// Sending now: how many are still to go…
    to_go: usize,
    /// …and how many of this round are done.
    sent: usize,
}
static PROGRESS: Mutex<Option<Progress>> = Mutex::new(None);

fn progress<T>(f: impl FnOnce(&mut Progress) -> T) -> T {
    f(PROGRESS.lock().unwrap().get_or_insert_with(Progress::default))
}

/// Called once the app runs: from then on what's added is made searchable.
pub fn start(s: &Shared) {
    let _ = APP.set(s.clone());
    poke();
}

/// The board changed: make what's new searchable (if anything is).
pub fn kick() {
    if DONE_REV.load(Ordering::Relaxed) == crate::board::rev() && progress(|p| p.problem.is_none()) {
        return;
    }
    poke();
}

/// Look again whatever happened (e.g. the key changed).
pub fn poke() {
    let Some(s) = APP.get().cloned() else { return };
    AGAIN.store(true, Ordering::SeqCst);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        while AGAIN.swap(false, Ordering::SeqCst) {
            work(&s).await;
        }
        RUNNING.store(false, Ordering::SeqCst);
        // (a poke that came just as it stopped)
        if AGAIN.load(Ordering::SeqCst) {
            poke();
        }
    });
}

async fn work(s: &Shared) {
    let (root, key, todo, rev) = {
        let app = s.app.lock().await;
        let Some(b) = app.board.as_ref() else { return };
        let rev = crate::board::rev();
        let key = match require_key(&app.config) {
            Ok(k) => k,
            Err(e) => {
                progress(|p| p.problem = Some(e.1));
                return;
            }
        };
        let failed = progress(|p| { p.problem = None; p.failed.clone() });
        let todo = with_store(&b.root, |st| wanted(b, st, &failed));
        (b.root.clone(), key, todo, rev)
    };
    if todo.is_empty() {
        DONE_REV.store(rev, Ordering::Relaxed);
        return;
    }
    eprintln!("Search: making {} pictures and texts searchable", todo.len());
    progress(|p| { p.to_go = todo.len(); p.sent = 0; });
    let mut todo = todo.into_iter().peekable();
    let mut running = tokio::task::JoinSet::new();
    let mut stop = None;
    loop {
        while running.len() < AT_ONCE && stop.is_none() && todo.peek().is_some() {
            let batch: Vec<(String, Source)> = todo.by_ref().take(BATCH).collect();
            running.spawn(embed_batch(s.http.clone(), key.clone(), root.clone(), batch));
        }
        let Some(done) = running.join_next().await else { break };
        let Ok(done) = done else { continue };
        progress(|p| { p.to_go = p.to_go.saturating_sub(done.len()); p.sent += done.len(); });
        for (k, v) in done {
            match v {
                Ok(v) => match with_store(&root, |st| st.add(&k, &v)) {
                    Ok(()) => {}
                    // (the board was deleted or moved)
                    Err(e) if e.kind() == io::ErrorKind::NotFound => stop = Some(String::new()),
                    Err(e) => {
                        eprintln!("Search: couldn't keep a vector: {e}");
                        stop = Some(e.to_string());
                    }
                },
                Err(Failed { stop: true, msg }) => stop = Some(msg),
                Err(Failed { msg, .. }) => {
                    eprintln!("Search: {} left out: {msg}", k.trim_start_matches("f:"));
                    progress(|p| p.failed.insert(k));
                }
            }
        }
        // (another board was opened: start over for it)
        if s.app.lock().await.board.as_ref().is_none_or(|b| b.root != root) {
            stop.get_or_insert_with(String::new);
        }
    }
    progress(|p| {
        p.to_go = 0;
        p.sent = 0;
        p.problem = stop.clone().filter(|m| !m.is_empty());
    });
    match stop {
        Some(m) if !m.is_empty() => eprintln!("Search: stopped: {m}"),
        Some(_) => AGAIN.store(true, Ordering::SeqCst),
        None => {
            DONE_REV.store(rev, Ordering::Relaxed);
            AGAIN.store(true, Ordering::SeqCst);   // (things added meanwhile)
        }
    }
}

// ---------- searching ----------

/// One item found.
#[derive(Serialize, ToSchema)]
pub struct Hit {
    pub id: String,
    pub kind: Kind,
    /// Id of the page it's on.
    pub page: String,
    /// How close it is to what was asked: for pictures about 0.2 (unrelated) to
    /// 0.5 (very close), texts score higher.
    pub score: f64,
    /// For a video: where in it the match is (seconds)…
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// …and that keyframe (relative to the board folder).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub still: Option<String>,
}

/// Search results, and how much of the board can be searched yet.
#[derive(Serialize, ToSchema)]
pub struct SearchOut {
    /// Images and videos, best first.
    pub pictures: Vec<Hit>,
    /// Texts, best first. (Ranked apart from pictures: a text is always much
    /// closer to words than any picture is, so in one list texts would come
    /// first whatever they say.)
    pub texts: Vec<Hit>,
    /// Items that can be found (have their vectors)…
    pub searchable: usize,
    /// …of these.
    pub items: usize,
    /// Pictures and texts still being sent to the model…
    pub to_go: usize,
    /// …and those of them sent so far.
    pub sent: usize,
    /// What keeps items from becoming searchable, if anything (no key, no credit).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// Whether pictures or texts are being made searchable now.
pub fn indexing() -> bool {
    progress(|p| p.to_go > 0)
}

/// Recent searches' vectors (the same words again cost nothing).
static ASKED: Mutex<Vec<(String, Vec<f32>)>> = Mutex::new(vec![]);

/// The open board's items closest to `query`, best first: pictures and texts
/// apart, up to `limit` of each. `page`: only those on this page. Without a query: only how much is searchable.
pub async fn search(s: &Shared, query: &str, limit: usize, page: Option<&str>) -> OpResult<SearchOut> {
    let query = query.trim();
    let q = if query.is_empty() {
        None
    } else if let Some(v) = ASKED.lock().unwrap().iter().find(|(t, _)| t == query).map(|(_, v)| v.clone()) {
        Some(v)
    } else {
        let key = require_key(&s.app.lock().await.config)?;
        let v = embed(&s.http, &key, vec![Value::String(query.into())]).await.map(|mut v| v.remove(0)).map_err(|e| {
            ApiError(if e.stop { StatusCode::PRECONDITION_REQUIRED } else { StatusCode::BAD_GATEWAY }, format!("couldn't search: {}", e.msg))
        })?;
        let mut asked = ASKED.lock().unwrap();
        asked.push((query.into(), v.clone()));
        if asked.len() > 64 {
            asked.remove(0);
        }
        Some(v)
    };
    let app = s.app.lock().await;
    let b = app.board.as_ref().ok_or_else(|| ApiError(StatusCode::CONFLICT, "no board is open".into()))?;
    let page = match page.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => Some(b.find_page(p).ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("there's no page called \"{p}\"")))?.id.clone()),
        None => None,
    };
    let (mut results, mut searchable, mut items) = (vec![], 0, 0);
    with_text_keys(b, |texts| with_store(&b.root, |st| {
        for it in &b.index.items {
            if it.priority == Priority::Disabled || page.as_ref().is_some_and(|p| *p != it.page) {
                continue;
            }
            items += 1;
            // (its keys, and for a video's keyframes their times)
            let keys: Vec<(String, Option<f64>)> = match it.kind {
                Kind::Text => texts.get(&it.file).map(|k| (k.1.clone(), None)).into_iter().collect(),
                _ => pictures(it).map(|(f, t)| (format!("f:{f}"), t)).collect(),
            };
            if !keys.iter().any(|(k, _)| st.at.contains_key(k)) {
                continue;
            }
            searchable += 1;
            let Some(q) = &q else { continue };
            let best = keys.iter().filter_map(|(k, t)| st.score(k, q).map(|sc| (sc, *t, k))).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((score, at, k)) = best {
                let still = at.map(|_| k.trim_start_matches("f:").to_string());
                results.push(Hit { id: it.id.clone(), kind: it.kind, page: it.page.clone(), score: (score as f64 * 1000.0).round() / 1000.0, at, still });
            }
        }
    }));
    results.sort_by(|a, b| b.score.total_cmp(&a.score));
    let limit = limit.clamp(1, 200);
    let (texts, pictures): (Vec<Hit>, Vec<Hit>) = results.into_iter().partition(|h| h.kind == Kind::Text);
    let (pictures, texts) = (pictures.into_iter().take(limit).collect(), texts.into_iter().take(limit).collect());
    let (to_go, sent, problem) = progress(|p| (p.to_go, p.sent, p.problem.clone()));
    Ok(SearchOut { pictures, texts, searchable, items, to_go, sent, problem })
}
