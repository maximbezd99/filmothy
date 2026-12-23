use super::library::{board_name, name_of};
use super::{App, AppState, BoardSummary, JobOut, history::board_asked};
use crate::board::{Board, move_to, page_names, peek};
use crate::error::{Error, Result};
use std::collections::HashSet;

impl AppState {
    pub fn boards_of(&self, app: &App) -> Vec<BoardSummary> {
        let open: HashSet<String> = self.screens().into_iter().filter(|s| s.open).filter_map(|s| s.screen.board).collect();
        let mut out: Vec<BoardSummary> = self.library.all().into_iter().map(|b| {
            let peek = app.boards.get(&b.id).map_or_else(|| self.library.peek(&b.root), |on| Some(peek::of(on.board.items())));
            BoardSummary {
                name: b.name(),
                path: b.root.display().to_string(),
                count: peek.as_ref().map_or(0, |p| p.count),
                previews: peek.map(|p| p.previews).unwrap_or_default(),
                opened: app.config.opened.get(&b.id).copied().unwrap_or(0),
                open: open.contains(&b.id),
                id: b.id,
            }
        }).collect();
        out.sort_by(|a, b| b.opened.cmp(&a.opened).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    pub async fn boards(&self) -> Vec<BoardSummary> {
        self.boards_of(&*self.app.lock().await)
    }

    /// The whole board, or what changed since a revision.
    pub async fn board_json(&self, since: Option<u64>) -> Result<String> {
        let mut app = self.app.lock().await;
        let on = self.named(&mut app)?;
        Ok(on.views.board(&on.board, on.rev, since.filter(|s| *s <= self.clock.now()), self.jobs(&on.board)))
    }

    fn jobs(&self, b: &Board) -> Vec<JobOut> {
        b.generations().iter().filter(|g| g.job.is_some())
            .map(|g| JobOut { generation: g.clone(), progress: self.videos.progress(&g.id) }).collect()
    }

    /// The board used last, for what was left undone on it: videos on their way, pictures not searchable yet.
    pub(super) async fn load_last(&self) {
        let mut app = self.app.lock().await;
        let Some(last) = self.boards_of(&app).into_iter().find(|b| b.opened > 0) else { return };
        if let Err(e) = self.loaded(&mut app, &last.id) {
            eprintln!("The board \"{}\": {}", last.name, e.msg);
        }
    }

    pub(super) fn summary(&self, app: &App, id: &str) -> Result<BoardSummary> {
        self.boards_of(app).into_iter().find(|b| b.id == id).ok_or_else(|| Error::not_found("the board disappeared"))
    }

    pub(super) async fn used(&self, id: &str) {
        self.app.lock().await.config.touch(id);
        self.clock.tick();
    }

    /// `pages`: the ones it starts with, if not one called Default. -> its id.
    pub async fn create(&self, name: &str, pages: &[String]) -> Result<String> {
        let pages = page_names(pages)?;
        let id = self.library.create(name)?;
        self.on_board(&id, |b| {
            if !pages.is_empty() { b.start_with(&pages) }
            Ok(())
        }).await?;
        self.used(&id).await;
        Ok(id)
    }

    pub async fn rename_board(&self, to: &str) -> Result<BoardSummary> {
        let (id, to) = (board_asked()?, board_name(to)?);
        let mut app = self.app.lock().await;
        let root = self.library.root_of(&id)?;
        self.library.free_but_for(&to, Some(&id))?;
        if to != name_of(&root) {
            let there = app.boards.contains_key(&id);
            self.let_go(&mut app, &id);
            let moved = move_to(&root, &self.library.dir.join(&to));
            if there {
                self.load(&mut app, &id, &self.library.root_of(&id)?)?;
            }
            moved.map_err(|e| Error::invalid(format!("couldn't rename the board: {e}")))?;
            self.clock.tick();
        }
        self.summary(&app, &id)
    }

    pub async fn delete_board(&self) -> Result<()> {
        let id = board_asked()?;
        let mut app = self.app.lock().await;
        self.let_go(&mut app, &id);
        self.library.delete(&self.library.root_of(&id)?)?;
        self.clock.tick();
        Ok(())
    }
}
