//! What the user has in front of them, as the app's pages say: an assistant that's asked to change "this" needs it.

use super::AppState;
use crate::board::Board;
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::{Mutex, MutexGuard}, time::{Duration, Instant}};
use utoipa::ToSchema;

/// A page that's there asks for news again within this time.
const GONE_AFTER: Duration = Duration::from_secs(10);
/// Browsers let one that's hidden do something only once a minute.
const HIDDEN_GONE_AFTER: Duration = Duration::from_secs(70);
const FORGOTTEN_AFTER: Duration = Duration::from_secs(24 * 3600);

/// What a page of the app shows.
#[derive(Deserialize, Serialize, ToSchema, Clone, Debug, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Screen {
    /// Id of the board. Left out: the list of boards.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub board: Option<String>,
    /// Id of the board's page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    /// The part of the page that's in sight, in canvas px.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
    /// Id of the item that's selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    /// Its text is being written.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub writing: bool,
    /// If that's a timeline: where in it they are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeline: Option<TimelineShown>,
    /// Id of the zone that's selected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// What they're searching the board for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// The browser tab is behind others, or the browser is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// It's the one they type in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub focused: bool,
}

#[derive(Deserialize, Serialize, ToSchema, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Deserialize, Serialize, ToSchema, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TimelineShown {
    /// Where the playhead is, in seconds.
    pub at: f64,
    /// Ids of the clips that are selected.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clips: Vec<String>,
}

/// A page of the app, in some browser of the user's.
#[derive(Serialize, ToSchema, Clone, Debug)]
pub struct ScreenOut {
    #[serde(flatten)]
    pub screen: Screen,
    /// Seconds since they last did something there.
    pub idle: u64,
    /// It's there now. If none is, the last one there was is listed.
    pub open: bool,
}

struct Seen {
    screen: Screen,
    moved: Instant,
    heard: Instant,
    /// Its requests that aren't answered yet.
    asking: usize,
    /// The last of them was cut off: the page was closed.
    left: bool,
}

/// By the browser tab.
#[derive(Default)]
pub struct Screens(Mutex<HashMap<String, Seen>>);

/// A page's request, while it isn't answered.
pub struct Asking<'a> {
    screens: &'a Screens,
    tab: String,
    answered: bool,
}

impl Asking<'_> {
    pub fn answered(mut self) {
        self.answered = true;
    }
}

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        if let Some(s) = self.screens.all().get_mut(&self.tab) {
            s.asking = s.asking.saturating_sub(1);
            s.left = !self.answered && s.asking == 0;
            s.heard = Instant::now();
        }
    }
}

impl Seen {
    fn there(&self) -> bool {
        let patience = if self.screen.hidden { HIDDEN_GONE_AFTER } else { GONE_AFTER };
        !self.left && (self.asking > 0 || self.heard.elapsed() < patience)
    }
}

impl Screens {
    fn all(&self) -> MutexGuard<'_, HashMap<String, Seen>> {
        self.0.lock().unwrap()
    }

    /// -> whether it shows another board than before.
    fn note(&self, tab: &str, screen: Screen) -> bool {
        let now = Instant::now();
        let mut all = self.all();
        all.retain(|_, s| s.heard.elapsed() < FORGOTTEN_AFTER);
        let was = all.get(tab);
        let another = was.is_none_or(|s| s.screen.board != screen.board);
        let moved = was.filter(|s| s.screen == screen).map_or(now, |s| s.moved);
        let asking = was.map_or(0, |s| s.asking) + 1;
        all.insert(tab.to_string(), Seen { screen, moved, heard: now, asking, left: false });
        another
    }
}

impl AppState {
    pub(super) async fn shows(&self, tab: String, screen: Screen) -> Asking<'_> {
        let board = screen.board.clone().filter(|id| self.library.root_of(id).is_ok());
        let another = self.screens.note(&tab, screen);
        let asking = Asking { screens: &self.screens, tab, answered: false };
        if let (true, Some(id)) = (another, board) {
            self.used(&id).await;
        }
        asking
    }

    /// The one in front and used last comes first.
    pub fn screens(&self) -> Vec<ScreenOut> {
        let all = self.screens.all();
        let mut found: Vec<&Seen> = all.values().filter(|s| s.there()).collect();
        found.sort_by_key(|s| (s.screen.hidden, !s.screen.focused, std::cmp::Reverse(s.moved)));
        if found.is_empty() {
            found.extend(all.values().max_by_key(|s| s.heard));
        }
        found.into_iter().map(|s| ScreenOut { screen: s.screen.clone(), idle: s.moved.elapsed().as_secs(), open: s.there() }).collect()
    }

    /// Where on this board the user is.
    pub fn looking(&self, b: &Board) -> Option<ScreenOut> {
        self.screens().into_iter().find(|s| s.open && s.screen.board.as_deref() == Some(b.id()))
    }
}
