//! On network drives and some synced folders the system tells of no changes, and anywhere it may
//! miss one: `sync` also looks through the folder now and then.

use super::{AppState, Shared};
use crate::board::{INDEX_FILE, IMAGES_DIR, TEXTS_DIR, VIDEOS_DIR};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::Notify;

/// A program saving a file may touch it several times.
const GATHER: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Watch {
    watcher: Mutex<Option<RecommendedWatcher>>,
    changed: Arc<AtomicBool>,
    wake: Arc<Notify>,
}

impl Watch {
    pub fn follow(&self, root: &Path) -> bool {
        let (changed, wake) = (self.changed.clone(), self.wake.clone());
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { return };
            if !matches!(e.kind, EventKind::Access(_)) && e.paths.iter().any(|p| shown(p)) {
                changed.store(true, Ordering::SeqCst);
                wake.notify_one();
            }
        });
        let watched = watcher.ok().and_then(|mut w| {
            w.watch(root, RecursiveMode::NonRecursive).ok()?;
            for dir in [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR] {
                let _ = w.watch(&root.join(dir), RecursiveMode::NonRecursive);
            }
            Some(w)
        });
        let ok = watched.is_some();
        *self.watcher.lock().unwrap() = watched;
        ok
    }

    pub fn stop(&self) {
        *self.watcher.lock().unwrap() = None;
    }

    pub fn watching(&self) -> bool {
        self.watcher.lock().unwrap().is_some()
    }

    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::SeqCst)
    }
}

fn shown(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    !name.starts_with('.') && name != INDEX_FILE
}

pub fn start(s: &Shared) {
    let s = s.clone();
    tokio::spawn(async move {
        loop {
            s.watch.wake.notified().await;
            tokio::time::sleep(GATHER).await;
            s.sync().await;
        }
    });
}

impl AppState {
    pub(super) fn watch_open(&self, root: Option<&Path>) {
        match root {
            Some(root) if !self.watch.follow(root) => eprintln!("The board's folder can't be watched: it's looked through every second instead."),
            Some(_) => {}
            None => self.watch.stop(),
        }
    }
}
