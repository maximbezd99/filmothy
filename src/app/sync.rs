//! Keeping up: files changed in the board's folder are noticed, and whoever
//! asks is told the revision, or waits for the next one.

use super::{AppState, SyncOut};
use crate::board::{Listing, display_path};
use std::time::{Duration, Instant};
use tokio::time;

/// A folder that can't be watched is looked through at most this often,
/// however many ask…
const RESCAN_EVERY: Duration = Duration::from_millis(900);
/// …and a watched one at least this often (in case a change went untold).
const RESCAN_ANYWAY: Duration = Duration::from_secs(30);

impl AppState {
    /// Pick up files changed on disk and report the current revision.
    pub async fn sync(&self) -> SyncOut {
        // The folder is looked through when the system says something in it
        // changed (see `watch`). Unwatched, every open page, phone and
        // assistant asks about once a second: once a second is enough for all.
        // (Its folders are listed without holding the board: that's what takes a while.)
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
            let listing = tokio::task::spawn_blocking({ let root = root.clone(); move || Listing::of(&root) }).await.ok();
            if let Some(listing) = listing {
                // (the same board still, or it's not for this one)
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

    /// Like `sync`, but if nothing has changed since revision `since`, wait (up to
    /// ~25 s) and answer as soon as something does. Changes made through the API
    /// or MCP arrive at once; files changed in the folder within a second.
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
