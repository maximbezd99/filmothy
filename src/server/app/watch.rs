//! On network drives and some synced folders the system tells of no changes, and anywhere it may
//! miss one: the boards that pages show are also looked through now and then.

use super::{AppState, Shared};
use crate::board::{INDEX_FILE, IMAGES_DIR, Listing, TEXTS_DIR, VIDEOS_DIR};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

/// A program saving a file may touch it several times.
const GATHER: Duration = Duration::from_millis(150);
/// When the folder can't be watched, however many pages ask.
const RESCAN_EVERY: Duration = Duration::from_millis(900);
/// When it's watched, in case a change went untold.
const RESCAN_ANYWAY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Watch {
    wake: Arc<Notify>,
}

/// One board's folder.
pub struct Watching {
    /// None: it can't be.
    watcher: Option<RecommendedWatcher>,
    changed: Arc<AtomicBool>,
    looked: Option<Instant>,
}

impl Watch {
    pub fn follow(&self, root: &Path) -> Watching {
        let told = Arc::new(AtomicBool::new(false));
        let (changed, wake) = (told.clone(), self.wake.clone());
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            let Ok(e) = e else { return };
            if !matches!(e.kind, EventKind::Access(_)) && e.paths.iter().any(|p| shown(p)) {
                changed.store(true, Ordering::SeqCst);
                wake.notify_one();
            }
        });
        let watcher = watcher.ok().and_then(|mut w| {
            w.watch(root, RecursiveMode::NonRecursive).ok()?;
            for dir in [IMAGES_DIR, VIDEOS_DIR, TEXTS_DIR] {
                let _ = w.watch(&root.join(dir), RecursiveMode::NonRecursive);
            }
            Some(w)
        });
        if watcher.is_none() {
            eprintln!("{} can't be watched: it's looked through every second instead.", root.display());
        }
        Watching { watcher, changed: told, looked: None }
    }
}

impl Watching {
    fn due(&mut self) -> bool {
        let every = if self.watcher.is_some() { RESCAN_ANYWAY } else { RESCAN_EVERY };
        let due = self.changed.swap(false, Ordering::SeqCst) || self.looked.is_none_or(|t| t.elapsed() >= every);
        if due {
            self.looked = Some(Instant::now());
        }
        due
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
            let told = s.app.lock().await.boards.values().filter(|l| l.watching.changed.load(Ordering::SeqCst))
                .map(|l| l.board.id().to_string()).collect::<Vec<_>>();
            for id in told {
                s.look_through_folder(&id).await;
            }
        }
    });
}

impl AppState {
    /// Finds what other programs did in a board's folder, if it's time to.
    pub(super) async fn look_through_folder(&self, id: &str) {
        let dir = {
            let mut app = self.app.lock().await;
            let Some(on) = app.boards.get_mut(id) else { return };
            if !on.watching.due() || on.board.move_dropped().is_err() {
                return;
            }
            on.board.root().to_path_buf()
        };
        // Listed without holding the boards: this is what takes a while.
        if let Ok(listing) = tokio::task::spawn_blocking(move || Listing::of(&dir)).await
            && let Err(e) = self.on_board(id, |b| { b.apply(listing); Ok(()) }).await {
                eprintln!("What's new on the board {id}: {e}");
            }
    }
}
