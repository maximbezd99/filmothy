use super::{AppState, views::Views};
use crate::board::Board;
use crate::error::{Error, Result};

pub struct Open {
    pub board: Board,
    pub views: Views,
}

impl AppState {
    pub async fn read<T>(&self, f: impl FnOnce(&Board) -> Result<T>) -> Result<T> {
        let mut app = self.app.lock().await;
        let open = app.open.as_mut().ok_or_else(Error::no_board)?;
        let out = f(&open.board);
        self.commit(open)?;
        out
    }

    pub async fn write<T>(&self, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        let mut app = self.app.lock().await;
        let open = app.open.as_mut().ok_or_else(Error::no_board)?;
        let out = f(&mut open.board);
        self.commit(open)?;
        out
    }

    /// Has to follow reading the board's files too: one may be found changed on disk.
    /// Pages hear of a change even if it couldn't be saved.
    pub(super) fn commit(&self, open: &mut Open) -> Result<()> {
        let changes = open.board.take_changes();
        let saved = if changes.index { open.board.save() } else { Ok(()) };
        if !changes.is_empty() {
            let rev = self.clock.tick();
            open.views.apply(&open.board, &changes, rev);
            self.keyframes.wake();
            self.sounds.wake();
            // Only what changed: looking through the whole of a large board each time is slow.
            self.search.changed(&changes.items);
        }
        saved
    }

    /// Before the board's folder is moved: Windows refuses while anything in it is open.
    pub(super) fn let_go(&self) {
        self.watch_open(None);
        self.close_videos();
    }

    pub(super) fn close_videos(&self) {
        if let Ok(media) = &self.media {
            media.close();
        }
    }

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
    pub fn board(&self) -> Option<&Board> {
        self.open.as_ref().map(|o| &o.board)
    }
}
