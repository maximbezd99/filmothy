//! The open board, and the one way to it: `read` and `write`. After either,
//! `commit` takes what the board says changed, saves it, moves the clock on,
//! brings what pages are sent up to date, and wakes the workers.

use super::{AppState, views::Views};
use crate::board::Board;
use crate::error::{Error, Result};

/// The open board, and what pages showing it were last sent.
pub struct Open {
    pub board: Board,
    pub views: Views,
}

impl AppState {
    /// Something worked out from the open board.
    pub async fn read<T>(&self, f: impl FnOnce(&Board) -> Result<T>) -> Result<T> {
        let mut app = self.app.lock().await;
        let open = app.open.as_mut().ok_or_else(Error::no_board)?;
        let out = f(&open.board);
        // (looking may have found files changed on disk)
        self.commit(open)?;
        out
    }

    /// Change the open board.
    pub async fn write<T>(&self, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        let mut app = self.app.lock().await;
        let open = app.open.as_mut().ok_or_else(Error::no_board)?;
        let out = f(&mut open.board);
        self.commit(open)?;
        out
    }

    /// Make what changed on the board known: saved, a new revision, pages'
    /// views, the workers. (Pages hear of it even if it couldn't be saved.)
    pub(super) fn commit(&self, open: &mut Open) -> Result<()> {
        let changes = open.board.take_changes();
        let saved = if changes.index { open.board.save() } else { Ok(()) };
        if !changes.is_empty() {
            let rev = self.clock.tick();
            open.views.apply(&open.board, &changes, rev);
            self.keyframes.wake();
            self.sounds.wake();
            // (only what changed: looking through the whole board each time is slow on a large one)
            self.search.changed(&changes.items);
        }
        saved
    }

    /// `board` is the open one now.
    pub(super) fn show(&self, app: &mut super::App, board: Board) {
        let rev = self.clock.tick();
        let views = Views::new(&board, rev);
        self.watch_open(Some(board.root()));
        app.open = Some(Open { board, views });
        self.keyframes.wake();
        self.sounds.wake();
        self.search.wake();
    }
}

impl super::App {
    /// The open board, to look at while holding the app (no changes are made
    /// known from here: change it through `AppState::write`).
    pub fn board(&self) -> Option<&Board> {
        self.open.as_ref().map(|o| &o.board)
    }
}
