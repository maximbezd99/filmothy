//! The boards kept in memory. Which ones shows nowhere: all there is of a board is in its folder, and one that's
//! asked for is read from there if it isn't here.

use super::{App, AppState, history::{By, Caller, as_caller, board_asked}, views::Views, watch::Watching};
use crate::board::{Board, Past};
use crate::error::{Error, Result};
use std::{path::Path, time::Instant};

const BOARDS: usize = 16;
/// Of all of them together: about 600 MB.
const ITEMS: usize = 200_000;

pub struct Loaded {
    pub board: Board,
    pub views: Views,
    /// The last that changed anything shown of it.
    pub rev: u64,
    pub(super) watching: Watching,
    used: Instant,
}

impl AppState {
    /// `f` is what the user asked for, in the page or over the REST API, on that board.
    pub async fn for_user<T>(&self, board: &str, f: impl Future<Output = T>) -> Result<T> {
        self.library.root_of(board)?;
        Ok(as_caller(Caller { by: By::User, board: Some(board.to_string()) }, f).await)
    }

    /// On the board whoever is asking has named.
    pub async fn read<T>(&self, f: impl FnOnce(&Board) -> Result<T>) -> Result<T> {
        self.write(|b| f(b)).await
    }

    pub async fn write<T>(&self, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        let mut app = self.app.lock().await;
        let on = self.named(&mut app)?;
        let out = f(&mut on.board);
        self.commit(on)?;
        out
    }

    /// For what goes on after the call that asked for it.
    pub(super) async fn on_board<T>(&self, id: &str, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        self.on_board_in(&mut *self.app.lock().await, id, f)
    }

    pub(super) fn on_board_in<T>(&self, app: &mut App, id: &str, f: impl FnOnce(&mut Board) -> Result<T>) -> Result<T> {
        let on = self.loaded(app, id)?;
        let out = f(&mut on.board);
        self.commit(on)?;
        out
    }

    pub(super) fn named<'a>(&self, app: &'a mut App) -> Result<&'a mut Loaded> {
        self.loaded(app, &board_asked()?)
    }

    pub(super) fn loaded<'a>(&self, app: &'a mut App, id: &str) -> Result<&'a mut Loaded> {
        let root = self.library.root_of(id)?;
        // Another program may have moved its folder.
        if app.boards.get(id).is_none_or(|on| on.board.root() != root) {
            self.unload(app, id);
            if self.load(app, id, &root)? {
                self.assistants.board_reopened(id);
            }
        }
        let on = app.boards.get_mut(id).expect("it was just put there");
        on.used = Instant::now();
        Ok(on)
    }

    /// -> whether it was in memory before: other programs may have changed it since.
    pub(super) fn load(&self, app: &mut App, id: &str, root: &Path) -> Result<bool> {
        let board = Board::open(root).map_err(|e| Error::new(e.kind, format!("could not open the board: {e}")))?;
        self.make_room(app, board.items().len());
        let rev = self.clock.tick();
        let again = self.history.opened(id, rev);
        let views = Views::new(&board, rev);
        app.boards.insert(id.to_string(), Loaded { views, board, rev, watching: self.watch.follow(root), used: Instant::now() });
        self.videos.wake();
        self.keyframes.wake();
        self.sounds.wake();
        self.search.wake();
        Ok(again)
    }

    /// The ones not used for longest go.
    fn make_room(&self, app: &mut App, coming: usize) {
        while app.boards.len() >= BOARDS || app.boards.values().map(|l| l.board.items().len()).sum::<usize>() + coming > ITEMS {
            let Some(id) = app.boards.iter().min_by_key(|(_, l)| l.used).map(|(id, _)| id.clone()) else { return };
            self.unload(app, &id);
        }
    }

    pub(super) fn unload(&self, app: &mut App, id: &str) {
        app.boards.remove(id);
        self.search.forget(id);
    }

    /// Has to follow reading the board's files too: one may be found changed on disk.
    /// Pages hear of a change even if it couldn't be saved.
    /// -> the revision it made, if that can be taken back.
    pub(super) fn commit(&self, on: &mut Loaded) -> Result<Option<u64>> {
        let changes = on.board.take_changes();
        let saved = if changes.unsaved() { on.board.save() } else { Ok(()) };
        let mut made = None;
        if !changes.is_empty() {
            on.rev = self.clock.tick();
            on.views.apply(&on.board, &changes, on.rev);
            let past = Past::of(&on.board, &changes);
            if !past.is_empty() {
                self.history.note(on.board.id(), on.rev, past);
                made = Some(on.rev);
            }
            self.keyframes.wake();
            self.sounds.wake();
            // Only what changed: looking through the whole of a large board each time is slow.
            self.search.changed(on.board.id(), &changes.items);
        }
        saved.map(|_| made)
    }

    /// Before the board's folder is moved: Windows refuses while anything in it is open.
    pub(super) fn let_go(&self, app: &mut App, id: &str) {
        self.unload(app, id);
        self.close_videos();
    }

    pub(super) fn close_videos(&self) {
        if let Ok(media) = &self.media {
            media.close();
        }
    }
}

impl App {
    /// The last used first.
    pub(super) fn in_memory(&self) -> Vec<&Loaded> {
        let mut all: Vec<&Loaded> = self.boards.values().collect();
        all.sort_by_key(|l| std::cmp::Reverse(l.used));
        all
    }
}
