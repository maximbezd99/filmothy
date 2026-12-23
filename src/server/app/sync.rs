use super::{AppState, Screen, SyncOut};
use std::time::Duration;
use tokio::time::Instant;

/// Whatever stands between may cut off what's silent for longer.
const WAIT: Duration = Duration::from_secs(25);

impl AppState {
    /// What's new on the board that's shown, or in the library. With `since`: once there's something newer than that.
    /// `tab`: says which page of the app is asking.
    pub async fn sync(&self, tab: Option<String>, screen: Screen, since: Option<u64>) -> SyncOut {
        let board = screen.board.clone();
        let asking = match tab {
            Some(tab) => Some(self.shows(tab, screen).await),
            None => None,
        };
        let until = Instant::now() + WAIT;
        let out = loop {
            let now = self.clock.now();
            let out = self.news(board.as_deref()).await;
            if since != Some(out.rev) || Instant::now() >= until {
                break out;
            }
            self.clock.changed(now, Duration::from_secs(1)).await;
        };
        if let Some(a) = asking {
            a.answered();
        }
        out
    }

    async fn news(&self, board: Option<&str>) -> SyncOut {
        let library = SyncOut { rev: self.clock.now(), name: None, ui: self.settings.ui_version.clone(), indexing: false };
        let Some(id) = board else { return library };
        self.look_through_folder(id).await;
        let mut app = self.app.lock().await;
        match self.loaded(&mut app, id) {
            Ok(on) => SyncOut { rev: on.rev, name: Some(on.board.name()), indexing: self.search.indexing(id), ..library },
            Err(_) => library,
        }
    }
}
