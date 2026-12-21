//! Watching the open board's folder: the system says when a file in it
//! changes, and only then is the folder looked through, at once. A large
//! board costs nothing while nothing changes.
//!
//! Some folders tell nothing (network drives, some synced folders), and a
//! message may be missed: the folder is also looked through every 30 s. If
//! it can't be watched at all, it's looked through every second, as before.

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

/// How long changes are gathered before the folder is looked through (a
/// program saving a file may touch it several times).
const GATHER: Duration = Duration::from_millis(150);

#[derive(Default)]
pub struct Watch {
    /// The open board's watcher, if it could be watched.
    watcher: Mutex<Option<RecommendedWatcher>>,
    /// Something changed in the folder since it was last looked through.
    changed: Arc<AtomicBool>,
    /// Told when something changed.
    wake: Arc<Notify>,
}

impl Watch {
    /// Watch the board in `root` (in place of any other). -> whether it can be.
    pub fn follow(&self, root: &Path) -> bool {
        let (changed, wake) = (self.changed.clone(), self.wake.clone());
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { return };
            if !matches!(e.kind, EventKind::Access(_)) && e.paths.iter().any(|p| shown(p)) {
                changed.store(true, Ordering::SeqCst);
                wake.notify_one();
            }
        });
        // (the board's folder for files dropped in it; its folders of files, not the ones under them)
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

    /// No board is open.
    pub fn stop(&self) {
        *self.watcher.lock().unwrap() = None;
    }

    /// Whether the folder is watched (else it's looked through every second).
    pub fn watching(&self) -> bool {
        self.watcher.lock().unwrap().is_some()
    }

    /// Whether something changed since this was last asked.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::SeqCst)
    }
}

/// Whether a change to this file may change what's shown: not the app's own
/// index, nor its hidden files and folders (keyframes, posters, search, trash).
fn shown(path: &Path) -> bool {
    let name = path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    !name.starts_with('.') && name != INDEX_FILE
}

/// Start looking through the folder whenever it changes.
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
    /// Watch the open board's folder, if one is open.
    pub(super) fn watch_open(&self, root: Option<&Path>) {
        match root {
            Some(root) if !self.watch.follow(root) => eprintln!("The board's folder can't be watched: it's looked through every second instead."),
            Some(_) => {}
            None => self.watch.stop(),
        }
    }
}
