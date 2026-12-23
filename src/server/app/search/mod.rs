//! An embedding model puts pictures and words about the same thing close together: every image,
//! keyframe and text gets a vector, and a search finds those closest to its own words'.
//! A video counts as its closest keyframe, which also says where in it the match is.

mod index;
mod store;
mod words;
mod work;

pub use index::{Source, TextKeys, wanted};
pub use store::Store;
pub use words::WithWords;

use super::AppState;
use crate::board::{Board, Item, Kind, Pick, Priority, pick};
use crate::error::{Error, ErrorKind, Result};
use index::{pictures, with_text_keys};
use serde::Serialize;
use serde_json::Value;
use std::{collections::{BTreeSet, HashMap, HashSet}, path::Path, sync::{Arc, Mutex}};
use tokio::sync::Notify;
use utoipa::ToSchema;

#[derive(Default)]
pub struct Search {
    boards: Mutex<HashMap<String, Arc<Vectors>>>,
    /// Recent searches' vectors: the same words again cost nothing.
    asked: Mutex<Vec<(String, Vec<f32>)>>,
    wake: Notify,
}

/// One board's.
#[derive(Default)]
struct Vectors {
    store: Mutex<Option<Store>>,
    text_keys: Mutex<TextKeys>,
    progress: Mutex<Progress>,
    todo: Mutex<Todo>,
}

#[derive(Default)]
enum Todo {
    #[default]
    All,
    Items(HashSet<String>),
}

#[derive(Default, Clone)]
struct Progress {
    problem: Option<String>,
    /// Not tried again while the board is in memory.
    failed: HashSet<String>,
    to_go: usize,
    sent: usize,
}

impl Search {
    fn of(&self, id: &str) -> Arc<Vectors> {
        self.boards.lock().unwrap().entry(id.to_string()).or_default().clone()
    }

    /// The board has been in memory all along.
    fn still(&self, id: &str, of: &Arc<Vectors>) -> bool {
        self.boards.lock().unwrap().get(id).is_some_and(|now| Arc::ptr_eq(now, of))
    }

    pub fn forget(&self, id: &str) {
        self.boards.lock().unwrap().remove(id);
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Everything on every board is looked at again: there's a key now, say.
    pub fn wake_all(&self) {
        for v in self.boards.lock().unwrap().values() {
            *v.todo.lock().unwrap() = Todo::All;
        }
        self.wake();
    }

    pub fn changed(&self, id: &str, changed: &BTreeSet<String>) {
        if changed.is_empty() {
            return;
        }
        if let Todo::Items(items) = &mut *self.of(id).todo.lock().unwrap() {
            items.extend(changed.iter().cloned());
        }
        self.wake();
    }

    pub fn indexing(&self, id: &str) -> bool {
        self.of(id).progress.lock().unwrap().to_go > 0
    }
}

impl Vectors {
    fn take_todo(&self) -> Option<Todo> {
        match std::mem::replace(&mut *self.todo.lock().unwrap(), Todo::Items(HashSet::new())) {
            Todo::Items(items) if items.is_empty() => None,
            todo => Some(todo),
        }
    }

    fn progress<T>(&self, f: impl FnOnce(&mut Progress) -> T) -> T {
        f(&mut self.progress.lock().unwrap())
    }

    fn with_store<T>(&self, root: &Path, f: impl FnOnce(&mut Store) -> T) -> T {
        f(self.store.lock().unwrap().get_or_insert_with(|| Store::load(root)))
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
    /// By what things show or are about. Without a query, only says how much is searchable.
    pub async fn search(&self, query: &str, limit: usize, among: &Pick) -> Result<SearchOut> {
        let query = query.trim();
        let q = if query.is_empty() { None } else { Some(self.query_vector(query).await?) };
        let mut out = self.read(|b| {
            Ok(self.rank(b, q.as_deref(), &pick(b, among)?.items))
        }).await?;
        let limit = limit.clamp(1, 200);
        out.pictures.truncate(limit);
        out.texts.truncate(limit);
        Ok(out)
    }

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

    fn rank(&self, b: &Board, q: Option<&[f32]>, among: &[&Item]) -> SearchOut {
        let (mut results, mut searchable, mut items) = (vec![], 0, 0);
        let of = self.search.of(b.id());
        with_text_keys(&of.text_keys, b, |texts| of.with_store(b.root(), |st| {
            for it in among.iter().copied() {
                if it.priority == Priority::Disabled {
                    continue;
                }
                items += 1;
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
        let p = of.progress(|p| p.clone());
        SearchOut { pictures, texts, searchable, items, to_go: p.to_go, sent: p.sent, problem: p.problem }
    }
}

fn best(st: &Store, it: &Item, keys: &[(String, Option<f64>)], q: &[f32]) -> Option<Hit> {
    let (score, at, k) = keys.iter().filter_map(|(k, t)| st.score(k, q).map(|sc| (sc, *t, k))).max_by(|a, b| a.0.total_cmp(&b.0))?;
    let still = at.map(|_| k.trim_start_matches("f:").to_string());
    Some(Hit { id: it.id.clone(), kind: it.kind, page: it.page.clone(), score: (score as f64 * 1000.0).round() / 1000.0, at, still })
}
