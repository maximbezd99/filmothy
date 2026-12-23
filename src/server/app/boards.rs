use super::library::{board_name, name_of};
use super::{App, AppState, BoardSummary, JobOut, Shared};
use crate::board::{Board, move_to, real_path};
use crate::error::{Error, Result};

impl AppState {
    pub fn boards_of(&self, app: &App) -> Vec<BoardSummary> {
        let open = app.open.as_ref().map(|o| name_of(o.board.root()));
        let mut out: Vec<BoardSummary> = self.library.names().into_iter().map(|name| {
            let path = self.library.dir.join(&name);
            let peek = self.library.peek(&path);
            BoardSummary {
                path: path.display().to_string(),
                count: peek.as_ref().map_or(0, |p| p.count),
                previews: peek.map(|p| p.previews).unwrap_or_default(),
                opened: app.config.opened.get(&name).copied().unwrap_or(0),
                open: open.as_deref() == Some(name.as_str()),
                name,
            }
        }).collect();
        out.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    pub async fn boards(&self) -> Vec<BoardSummary> {
        self.boards_of(&*self.app.lock().await)
    }

    pub fn page_of(&self, app: &App, since: Option<u64>) -> Option<String> {
        let open = app.open.as_ref()?;
        Some(open.views.page(&open.board, self.clock.now(), since, self.jobs(&open.board)))
    }

    pub async fn page(&self, since: Option<u64>) -> Result<String> {
        self.page_of(&*self.app.lock().await, since).ok_or_else(Error::no_board)
    }

    pub fn jobs(&self, b: &Board) -> Vec<JobOut> {
        b.generations().iter().filter(|g| g.job.is_some())
            .map(|g| JobOut { generation: g.clone(), progress: self.videos.progress(&g.id) }).collect()
    }

    pub async fn open(self: &Shared, name: &str) -> Result<()> {
        let dir = self.library.board_dir(name)?;
        let board = Board::open(&dir).map_err(|e| Error::invalid(format!("could not open the board: {e}")))?;
        let mut app = self.app.lock().await;
        app.config.touch(&name_of(board.root()));
        self.follow_jobs(&board);
        self.show(&mut app, board);
        Ok(())
    }

    pub async fn open_first(self: &Shared, name: Option<String>) {
        let last = self.app.lock().await.config.last.clone();
        let Some(name) = name.or_else(|| last.filter(|n| self.library.board_dir(n).is_ok())) else { return };
        if let Err(e) = self.open(&name).await {
            eprintln!("Could not open the board \"{name}\": {}", e.msg);
        }
    }

    pub async fn create(self: &Shared, name: &str) -> Result<()> {
        let name = self.library.create(name)?;
        self.open(&name).await
    }

    pub async fn rename_board(&self, name: &str, to: &str) -> Result<BoardSummary> {
        let from = self.library.board_dir(name)?;
        let old = name_of(&from);
        let to = board_name(to)?;
        let dest = self.library.dir.join(&to);
        // With only its case changed, the name finds this same board.
        if to != old && self.library.board_dir(&to).is_ok_and(|d| d != from) {
            return Err(Error::invalid(format!("there's already a board called \"{to}\"")));
        }
        let mut app = self.app.lock().await;
        let root = real_path(&from).unwrap_or(from.clone());
        let was_open = app.open.as_ref().is_some_and(|o| o.board.root() == root);
        if to != old {
            if was_open {
                self.let_go();
            }
            if let Err(e) = move_to(&from, &dest) {
                if was_open {
                    self.watch_open(Some(&root));
                }
                return Err(Error::invalid(format!("couldn't rename the board: {e}")));
            }
            app.config.board_moved(&old, Some(&to));
            if let Ok(new) = real_path(&dest) {
                self.videos.board_moved(&root, &new);
            }
            match was_open {
                true => self.show(&mut app, Board::open(&dest)?),
                false => { self.clock.tick(); }
            }
        }
        self.boards_of(&app).into_iter().find(|b| b.name == to).ok_or_else(|| Error::not_found("the board disappeared"))
    }

    pub async fn delete_board(&self, name: &str) -> Result<()> {
        let dir = self.library.board_dir(name)?;
        let old = name_of(&dir);
        let mut app = self.app.lock().await;
        if app.open.as_ref().is_some_and(|o| o.board.root() == real_path(&dir).unwrap_or(dir.clone())) {
            app.open = None;
            self.let_go();
        }
        self.library.delete(&dir)?;
        app.config.board_moved(&old, None);
        self.clock.tick();
        Ok(())
    }

    pub async fn close(&self) {
        let mut app = self.app.lock().await;
        app.open = None;
        self.watch_open(None);
        app.config.last = None;
        app.config.save();
        self.clock.tick();
    }
}
