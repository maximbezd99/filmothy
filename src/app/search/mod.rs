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

mod index;
mod store;
mod work;

pub use index::{Source, TextKeys, wanted};
pub use store::Store;

use super::AppState;
use crate::board::{Board, Item, Kind, Priority};
use crate::error::{Error, Kind as ErrorKind, Result};
use index::{pictures, with_text_keys};
use serde::Serialize;
use serde_json::Value;
use std::{collections::{BTreeSet, HashSet}, path::Path, sync::Mutex};
use tokio::sync::Notify;
use utoipa::ToSchema;

/// What search keeps: the open board's vectors and texts' keys, how sending
/// them is going, and recent searches.
#[derive(Default)]
pub struct Search {
    /// The open board's store (loaded when first needed).
    store: Mutex<Option<Store>>,
    text_keys: Mutex<TextKeys>,
    progress: Mutex<Progress>,
    /// Recent searches' vectors (the same words again cost nothing).
    asked: Mutex<Vec<(String, Vec<f32>)>>,
    /// What to look at next for anything new.
    todo: Mutex<Todo>,
    /// Told when there may be something new to make searchable.
    wake: Notify,
}

/// What may have something new to make searchable.
#[derive(Default)]
struct Todo {
    /// The whole board (it was opened, or the key changed).
    all: bool,
    /// Items added or changed since the last look.
    items: HashSet<String>,
}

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

impl Search {
    /// Look through the whole board for what's new to make searchable (it was
    /// opened, or the key changed).
    pub fn wake(&self) {
        self.todo.lock().unwrap().all = true;
        self.wake.notify_one();
    }

    /// These items were added or changed: make them searchable if they're new.
    pub fn changed(&self, items: &BTreeSet<String>) {
        if items.is_empty() {
            return;
        }
        self.todo.lock().unwrap().items.extend(items.iter().cloned());
        self.wake.notify_one();
    }

    /// What to look at now: the items changed, or (`None`) the whole board.
    fn take_todo(&self) -> Option<HashSet<String>> {
        let Todo { all, items } = std::mem::take(&mut *self.todo.lock().unwrap());
        (!all).then_some(items)
    }

    /// Whether pictures or texts are being made searchable now.
    pub fn indexing(&self) -> bool {
        self.progress.lock().unwrap().to_go > 0
    }

    fn with_store<T>(&self, root: &Path, f: impl FnOnce(&mut Store) -> T) -> T {
        let mut s = self.store.lock().unwrap();
        if s.as_ref().is_none_or(|s| s.root != root) {
            *s = Some(Store::load(root));
        }
        f(s.as_mut().unwrap())
    }
}

pub use work::start;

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

impl AppState {
    /// The open board's items closest to `query`, best first: pictures and texts
    /// apart, up to `limit` of each. `page`: only those on this page. Without a
    /// query: only how much is searchable.
    pub async fn search(&self, query: &str, limit: usize, page: Option<&str>) -> Result<SearchOut> {
        let query = query.trim();
        let q = if query.is_empty() { None } else { Some(self.query_vector(query).await?) };
        let mut out = self.read(|b| {
            let page = match page.map(str::trim).filter(|p| !p.is_empty()) {
                Some(p) => Some(b.find_page(p).ok_or_else(|| Error::not_found(format!("there's no page called \"{p}\"")))?.id.clone()),
                None => None,
            };
            Ok(self.rank(b, q.as_deref(), page.as_deref()))
        }).await?;
        let limit = limit.clamp(1, 200);
        out.pictures.truncate(limit);
        out.texts.truncate(limit);
        Ok(out)
    }

    /// The words' vector: asked of the model, unless they were searched for lately.
    async fn query_vector(&self, query: &str) -> Result<Vec<f32>> {
        if let Some(v) = self.search.asked.lock().unwrap().iter().find(|(t, _)| t == query).map(|(_, v)| v.clone()) {
            return Ok(v);
        }
        let key = self.require_key(&self.app.lock().await.config)?;
        let v = self.openrouter.embed(&key, vec![Value::String(query.into())]).await.map(|mut v| v.remove(0)).map_err(|e| {
            Error::new(if e.stop { ErrorKind::NeedsKey } else { ErrorKind::Upstream }, format!("couldn't search: {}", e.msg))
        })?;
        let mut asked = self.search.asked.lock().unwrap();
        asked.push((query.into(), v.clone()));
        if asked.len() > 64 {
            asked.remove(0);
        }
        Ok(v)
    }

    /// The board's items scored against `q` (all of them, best first), and how
    /// much can be searched.
    fn rank(&self, b: &Board, q: Option<&[f32]>, page: Option<&str>) -> SearchOut {
        let (mut results, mut searchable, mut items) = (vec![], 0, 0);
        with_text_keys(&self.search.text_keys, b, |texts| self.search.with_store(b.root(), |st| {
            for it in b.items() {
                if it.priority == Priority::Disabled || page.is_some_and(|p| p != it.page) {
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
                if let Some(hit) = q.and_then(|q| best(st, it, &keys, q)) {
                    results.push(hit);
                }
            }
        }));
        results.sort_by(|a, b| b.score.total_cmp(&a.score));
        let (texts, pictures): (Vec<Hit>, Vec<Hit>) = results.into_iter().partition(|h| h.kind == Kind::Text);
        let p = self.search.progress.lock().unwrap().clone();
        SearchOut { pictures, texts, searchable, items, to_go: p.to_go, sent: p.sent, problem: p.problem }
    }
}

/// An item as a hit: its key closest to `q`.
fn best(st: &Store, it: &Item, keys: &[(String, Option<f64>)], q: &[f32]) -> Option<Hit> {
    let (score, at, k) = keys.iter().filter_map(|(k, t)| st.score(k, q).map(|sc| (sc, *t, k))).max_by(|a, b| a.0.total_cmp(&b.0))?;
    let still = at.map(|_| k.trim_start_matches("f:").to_string());
    Some(Hit { id: it.id.clone(), kind: it.kind, page: it.page.clone(), score: (score as f64 * 1000.0).round() / 1000.0, at, still })
}
