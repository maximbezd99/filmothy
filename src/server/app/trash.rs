//! What's been deleted: listed, put back, and erased once it has been there for `KEPT_FOR`.

use super::{AppState, BoardSummary, Shared, TrashedBoard, TrashedItem, views::trashed_item};
use crate::board::{Board, now, real_path};
use crate::error::{Error, Result};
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
    /// Of the open board, the last deleted first.
    pub async fn trashed_items(&self) -> Result<Vec<TrashedItem>> {
        self.write(|b| {
            told(b.tidy_trash(now()));
            Ok(b.trash().iter().rev().map(|g| trashed_item(b, g)).collect())
        }).await
    }

    /// The last deleted first.
    pub async fn trashed_boards(&self) -> Vec<TrashedBoard> {
        let _app = self.app.lock().await;
        told(self.tidy_library());
        self.library.trash().all().iter().rev().map(|g| {
            let peek = self.library.trashed_dir(&g.name).ok().and_then(|d| self.library.peek(&d));
            TrashedBoard {
                name: g.was.clone(),
                folder: g.name.clone(),
                count: peek.as_ref().map_or(0, |p| p.count),
                previews: peek.map(|p| p.previews).unwrap_or_default(),
                at: g.at,
                until: g.until(),
            }
        }).collect()
    }

    pub async fn restore_board(&self, folder: &str) -> Result<BoardSummary> {
        let app = self.app.lock().await;
        let name = self.library.restore(folder)?;
        self.clock.tick();
        self.boards_of(&app).into_iter().find(|b| b.name == name).ok_or_else(|| Error::not_found("the board disappeared"))
    }

    /// Of the open board.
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

    /// The library's, and that of every board, open or not.
    async fn tidy_trash(&self) {
        let mut app = self.app.lock().await;
        told(self.tidy_library());
        let open = app.board().map(|b| b.root().to_path_buf());
        for dir in self.library.names().iter().map(|n| self.library.dir.join(n)) {
            if Board::is_board(&dir) && real_path(&dir).ok() != open && Board::trash_due(&dir, now()) {
                // Opening a board tidies its trash.
                told(Board::open(&dir).map(|_| ()));
            }
        }
        if let Some(open) = app.open.as_mut() {
            told(open.board.tidy_trash(now()));
            told(self.commit(open));
        }
    }
}
