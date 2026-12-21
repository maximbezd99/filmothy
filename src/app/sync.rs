//! Keeping up: files changed in the board's folder are noticed, and whoever
//! asks is told the revision, or waits for the next one.

use super::{AppState, SyncOut};
use crate::board::{Listing, display_path};
use std::time::{Duration, Instant};
use tokio::time;

/// The folder is looked through at most this often, however many ask.
const RESCAN_EVERY: Duration = Duration::from_millis(900);

impl AppState {
    /// Pick up files changed on disk and report the current revision.
    pub async fn sync(&self) -> SyncOut {
        // Every open page, phone and assistant asks about once a second;
        // looking through the folder once a second is enough for all of them.
        // (Its folders are listed without holding the board: that's what takes a while.)
        let root = {
            let mut app = self.app.lock().await;
            let app = &mut *app;
            let due = app.rescanned.is_none_or(|t| t.elapsed() >= RESCAN_EVERY);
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
