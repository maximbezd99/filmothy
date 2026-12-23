use super::{AppState, SyncOut};
use crate::board::{Listing, display_path};
use std::time::{Duration, Instant};
use tokio::time;

/// When the folder can't be watched, however many pages and assistants ask.
const RESCAN_EVERY: Duration = Duration::from_millis(900);
/// When it's watched, in case a change went untold.
const RESCAN_ANYWAY: Duration = Duration::from_secs(30);

impl AppState {
    pub async fn sync(&self) -> SyncOut {
        let root = {
            let mut app = self.app.lock().await;
            let app = &mut *app;
            let every = if self.watch.watching() { RESCAN_ANYWAY } else { RESCAN_EVERY };
            let due = self.watch.take_changed() || app.rescanned.is_none_or(|t| t.elapsed() >= every);
            match app.open.as_mut() {
                Some(o) if due => {
                    app.rescanned = Some(Instant::now());
                    o.board.move_dropped().ok().map(|_| o.board.root().to_path_buf())
                }
                _ => None,
            }
        };
        if let Some(root) = root {
            // Listed without holding the board: this is what takes a while.
            let listing = tokio::task::spawn_blocking({ let root = root.clone(); move || Listing::of(&root) }).await.ok();
            if let Some(listing) = listing {
                let _ = self.write(|b| {
                    if b.root() == root {
                        b.apply(listing);
                    }
                    Ok(())
                }).await;
            }
        }
        let app = self.app.lock().await;
        let path = app.open.as_ref().map(|o| display_path(o.board.root()));
        SyncOut { rev: self.clock.now(), open: path.is_some(), path, ui: self.settings.ui_version.clone(), indexing: self.search.indexing() }
    }

    pub async fn sync_wait(&self, since: u64) -> SyncOut {
        let deadline = time::Instant::now() + Duration::from_secs(25);
        loop {
            let out = self.sync().await;
            if out.rev != since || time::Instant::now() >= deadline {
                return out;
            }
            self.clock.changed(since, Duration::from_secs(1)).await;
        }
    }
}
