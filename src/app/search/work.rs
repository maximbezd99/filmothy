//! Making the board searchable in the background: one worker, woken when the
//! board or the key changes, sends what has no vector yet, many at once.

use super::index::{Source, embed_batch, wanted};
use crate::app::{AppState, Shared};
use crate::openrouter::embed::Failed;
use std::{io, path::{Path, PathBuf}};

/// Requests to OpenRouter at once…
const AT_ONCE: usize = 32;
/// …each with this many pictures or texts (16 pictures: ~1.3 s, one: ~0.8 s).
const BATCH: usize = 16;

/// Start the worker: from then on what's added is made searchable.
pub fn start(s: &Shared) {
    let s = s.clone();
    tokio::spawn(async move {
        loop {
            s.search.wake.notified().await;
            s.make_searchable().await;
        }
    });
}

/// Why a round stopped early.
enum Stop {
    /// Nothing more can be sent (no key, no credit, can't keep them): say so.
    Problem(String),
    /// The board was closed, deleted or another opened: start over.
    Moved,
}

impl AppState {
    /// One round: send everything that has no vector yet.
    async fn make_searchable(&self) {
        let Some((root, key, todo)) = self.to_send().await else { return };
        if todo.is_empty() {
            return;
        }
        eprintln!("Search: making {} pictures and texts searchable", todo.len());
        self.progress(|p| { p.to_go = todo.len(); p.sent = 0; });
        let stop = self.send_all(&root, key, todo).await;
        self.progress(|p| {
            p.to_go = 0;
            p.sent = 0;
            p.problem = match &stop { Some(Stop::Problem(m)) => Some(m.clone()), _ => None };
        });
        match stop {
            Some(Stop::Problem(m)) => eprintln!("Search: stopped: {m}"),
            // (another board: look through it; what was added meanwhile is in the todo already)
            Some(Stop::Moved) => self.search.wake(),
            None => {}
        }
    }

    /// The open board's folder, the key, and what's to be sent; none if
    /// there's no board, or no key (then that's the problem).
    async fn to_send(&self) -> Option<(PathBuf, String, Vec<(String, Source)>)> {
        let app = self.app.lock().await;
        let b = &app.open.as_ref()?.board;
        let key = match self.require_key(&app.config) {
            Ok(k) => k,
            Err(e) => {
                self.progress(|p| p.problem = Some(e.msg));
                return None;
            }
        };
        let failed = self.progress(|p| { p.problem = None; p.failed.clone() });
        let only = self.search.take_todo();
        let todo = self.search.with_store(b.root(), |st| wanted(&self.search.text_keys, b, st, &failed, only.as_ref()));
        Some((b.root().to_path_buf(), key, todo))
    }

    /// Send `todo` in batches, many at once, keeping each vector as it comes.
    async fn send_all(&self, root: &Path, key: String, todo: Vec<(String, Source)>) -> Option<Stop> {
        let mut todo = todo.into_iter().peekable();
        let mut running = tokio::task::JoinSet::new();
        let mut stop = None;
        loop {
            while running.len() < AT_ONCE && stop.is_none() && todo.peek().is_some() {
                let batch: Vec<(String, Source)> = todo.by_ref().take(BATCH).collect();
                running.spawn(embed_batch(self.openrouter.clone(), key.clone(), root.to_path_buf(), batch));
            }
            let Some(done) = running.join_next().await else { return stop };
            let Ok(done) = done else { continue };
            self.progress(|p| { p.to_go = p.to_go.saturating_sub(done.len()); p.sent += done.len(); });
            for (k, v) in done {
                if let Some(s) = self.keep(root, k, v) {
                    stop = Some(s);
                }
            }
            if self.app.lock().await.open.as_ref().is_none_or(|o| o.board.root() != root) {
                stop.get_or_insert(Stop::Moved);
            }
        }
    }

    /// Keep a vector that came (or say why not).
    fn keep(&self, root: &Path, k: String, v: Result<Vec<f32>, Failed>) -> Option<Stop> {
        match v {
            Ok(v) => match self.search.with_store(root, |st| st.add(&k, &v)) {
                Ok(()) => None,
                // (the board was deleted or moved)
                Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Stop::Moved),
                Err(e) => {
                    eprintln!("Search: couldn't keep a vector: {e}");
                    Some(Stop::Problem(e.to_string()))
                }
            },
            Err(Failed { stop: true, msg }) => Some(Stop::Problem(msg)),
            Err(Failed { msg, .. }) => {
                eprintln!("Search: {} left out: {msg}", k.trim_start_matches("f:"));
                self.progress(|p| p.failed.insert(k));
                None
            }
        }
    }

    fn progress<T>(&self, f: impl FnOnce(&mut super::Progress) -> T) -> T {
        f(&mut self.search.progress.lock().unwrap())
    }
}
