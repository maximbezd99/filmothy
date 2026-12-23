//! What's been deleted: listed, put back, and erased once it has been there for `KEPT_FOR`.

use super::{AppState, BoardSummary, Shared, TrashedBoard, TrashedItem, views::trashed_item};
use crate::board::{Board, now};
use crate::error::Result;
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(3600);

pub fn start(s: &Shared) {
    let s = s.clone();
    tokio::spawn(async move {
        loop {
            s.tidy_trash().await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// What's left in the trash is no reason to stop: it's tried again in an hour.
fn told(tidied: Result<()>) {
    if let Err(e) = tidied {
        eprintln!("Couldn't tidy the trash: {e}");
    }
}

impl AppState {
    /// The last deleted first.
    pub async fn trashed_items(&self) -> Result<Vec<TrashedItem>> {
        self.write(|b| {
            told(b.tidy_trash(now()));
            Ok(b.trash().rev().map(|g| trashed_item(b, g)).collect())
        }).await
    }

    /// The last deleted first.
    pub async fn trashed_boards(&self) -> Vec<TrashedBoard> {
        let _app = self.app.lock().await;
        told(self.tidy_library());
        self.library.trashed().into_iter().map(|(id, g)| {
            let peek = self.library.peek(&self.library.trash().path(&g.name));
            TrashedBoard {
                id,
                count: peek.as_ref().map_or(0, |p| p.count),
                previews: peek.map(|p| p.previews).unwrap_or_default(),
                at: g.at,
                until: g.until(),
                name: g.was,
            }
        }).collect()
    }

    pub async fn restore_board(&self, id: &str) -> Result<BoardSummary> {
        let app = self.app.lock().await;
        self.library.restore(id)?;
        self.clock.tick();
        self.summary(&app, id)
    }

    pub async fn empty_trash(&self) -> Result<()> {
        self.write(Board::empty_trash).await
    }

    pub async fn empty_library_trash(&self) -> Result<()> {
        let _app = self.app.lock().await;
        let emptied = self.library.empty_trash();
        self.clock.tick();
        emptied.map(|_| ())
    }

    fn tidy_library(&self) -> Result<()> {
        if self.library.tidy_trash(now())? {
            self.clock.tick();
        }
        Ok(())
    }

    /// The library's, and that of every board.
    async fn tidy_trash(&self) {
        let mut app = self.app.lock().await;
        told(self.tidy_library());
        for b in self.library.all() {
            if let Some(on) = app.boards.get_mut(&b.id) {
                told(on.board.tidy_trash(now()));
                told(self.commit(on).map(|_| ()));
            } else if Board::is_board(&b.root) && Board::trash_due(&b.root, now()) {
                // Opening a board tidies its trash.
                told(Board::open(&b.root).map(|_| ()));
            }
        }
    }
}
