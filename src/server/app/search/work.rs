use super::{Todo, Vectors, index::{Source, embed_batch, wanted}};
use crate::app::{AppState, Shared};
use crate::openrouter::embed::Failed;
use std::{io, path::{Path, PathBuf}, sync::Arc};

const AT_ONCE: usize = 32;
/// 16 pictures take ~1.3 s, one ~0.8 s.
const BATCH: usize = 16;

pub fn start(s: &Shared) {
    let s = s.clone();
    tokio::spawn(async move {
        loop {
            s.search.wake.notified().await;
            while let Some(some) = s.to_send().await {
                s.make_searchable(some).await;
            }
        }
    });
}

enum Stop {
    Problem(String),
    /// The board was let go of, deleted or renamed.
    Moved,
}

struct ToSend {
    id: String,
    root: PathBuf,
    of: Arc<Vectors>,
    key: String,
    todo: Vec<(String, Source)>,
}

impl AppState {
    async fn make_searchable(&self, ToSend { id, root, of, key, todo }: ToSend) {
        eprintln!("Search: making {} pictures and texts searchable", todo.len());
        of.progress(|p| { p.to_go = todo.len(); p.sent = 0; });
        let stop = self.send_all(&id, &root, &of, key, todo).await;
        of.progress(|p| {
            p.to_go = 0;
            p.sent = 0;
            p.problem = match &stop { Some(Stop::Problem(m)) => Some(m.clone()), _ => None };
        });
        if let Some(Stop::Problem(m)) = stop {
            eprintln!("Search: stopped: {m}");
        }
    }

    /// Of the board used last that has something to send.
    async fn to_send(&self) -> Option<ToSend> {
        let app = self.app.lock().await;
        let key = self.require_key(&app.config);
        app.in_memory().into_iter().map(|l| &l.board).find_map(|b| {
            let of = self.search.of(b.id());
            let key = key.as_ref().map_err(|e| of.progress(|p| p.problem = Some(e.msg.clone()))).ok()?.clone();
            let only = match of.take_todo()? { Todo::All => None, Todo::Items(items) => Some(items) };
            let failed = of.progress(|p| { p.problem = None; p.failed.clone() });
            let todo = of.with_store(b.root(), |st| wanted(&of.text_keys, b, st, &failed, only.as_ref()));
            (!todo.is_empty()).then(|| ToSend { id: b.id().to_string(), root: b.root().to_path_buf(), of, key, todo })
        })
    }

    async fn send_all(&self, id: &str, root: &Path, of: &Arc<Vectors>, key: String, todo: Vec<(String, Source)>) -> Option<Stop> {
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
            of.progress(|p| { p.to_go = p.to_go.saturating_sub(done.len()); p.sent += done.len(); });
            for (k, v) in done {
                if let Some(s) = of.keep(root, k, v) {
                    stop = Some(s);
                }
            }
            if !self.search.still(id, of) {
                stop.get_or_insert(Stop::Moved);
            }
        }
    }
}

impl Vectors {
    fn keep(&self, root: &Path, k: String, v: Result<Vec<f32>, Failed>) -> Option<Stop> {
        match v {
            Ok(v) => match self.with_store(root, |st| st.add(&k, &v)) {
                Ok(()) => None,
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
}
