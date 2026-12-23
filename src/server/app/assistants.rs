//! What each assistant knows of the boards it works on: what it was told of others' changes, and which texts it hasn't
//! seen since they were changed.

use super::AppState;
use super::history::{By, Caller, as_caller, by};
use crate::board::{Board, Kind};
use crate::error::Result;
use std::{collections::{HashMap, HashSet}, sync::Mutex, time::{Duration, Instant}};

const FORGOTTEN_AFTER: Duration = Duration::from_secs(7 * 24 * 3600);

/// Of one board.
struct Seen {
    /// It was told what others changed up to this revision.
    rev: u64,
    /// The files of texts others changed up to `looked`, that it hasn't been shown since.
    unread: HashSet<String>,
    looked: u64,
    /// What it has read of the board isn't known: any text may have been changed since.
    unsure: bool,
}

impl Seen {
    fn new(rev: u64) -> Seen {
        Seen { rev, unread: HashSet::new(), looked: rev, unsure: false }
    }
}

struct Assistant {
    /// By their ids.
    boards: HashMap<String, Seen>,
    at: Instant,
    /// It began before the app was started, or was forgotten.
    from_before: bool,
}

impl Assistant {
    fn new(from_before: bool) -> Assistant {
        Assistant { boards: HashMap::new(), at: Instant::now(), from_before }
    }
}

/// By session. Programs that don't say who they are share one.
#[derive(Default)]
pub struct Assistants(Mutex<HashMap<String, Assistant>>);

impl Assistants {
    pub(super) fn board_reopened(&self, id: &str) {
        for a in self.0.lock().unwrap().values_mut() {
            if let Some(seen) = a.boards.get_mut(id) {
                seen.unsure = true;
            }
        }
    }

    fn on<T>(&self, session: &str, b: &Board, f: impl FnOnce(&mut Seen) -> T) -> Option<T> {
        self.0.lock().unwrap().get_mut(session)?.boards.get_mut(b.id()).map(f)
    }
}

impl AppState {
    /// A new one, that has read nothing yet.
    pub fn meet(&self, session: &str) {
        self.assistants.0.lock().unwrap().insert(session.to_string(), Assistant::new(false));
    }

    /// `f` is what the assistant asked for, on that board, if it takes one.
    pub async fn on_behalf<T>(&self, session: &str, board: Option<&str>, f: impl Future<Output = Result<T>>) -> Result<T> {
        if let Some(id) = board {
            self.works_on(session, id).await?;
        }
        as_caller(Caller { by: By::Assistant(session.to_string()), board: board.map(str::to_string) }, f).await
    }

    async fn works_on(&self, session: &str, id: &str) -> Result<()> {
        self.library.root_of(id)?;
        let begins = {
            let mut all = self.assistants.0.lock().unwrap();
            all.retain(|_, a| a.at.elapsed() < FORGOTTEN_AFTER);
            let a = all.entry(session.to_string()).or_insert_with(|| Assistant::new(!session.is_empty()));
            a.at = Instant::now();
            let begins = !a.boards.contains_key(id);
            if begins {
                a.boards.insert(id.to_string(), Seen { unsure: a.from_before, ..Seen::new(self.clock.now()) });
            }
            begins
        };
        if begins {
            self.used(id).await;
        }
        Ok(())
    }

    /// What others changed on the board since this assistant's last reply about it, in lines, and since which revision
    /// that is; it counts as told.
    /// `named`: items the reply is about anyway, so what the app did to them isn't news.
    pub async fn meanwhile(&self, session: &str, board: &str, named: &HashSet<u32>) -> Option<(u64, Vec<String>)> {
        let app = self.app.lock().await;
        let b = &app.boards.get(board)?.board;
        let me = By::Assistant(session.to_string());
        let from = self.assistants.on(session, b, |s| {
            self.look_through(s, b, &me);
            std::mem::replace(&mut s.rev, self.clock.now())
        })?;
        let news = self.history.lines(b, from, &me, named);
        (!news.is_empty()).then_some((from, news))
    }

    fn look_through(&self, s: &mut Seen, b: &Board, me: &By) {
        if std::mem::take(&mut s.unsure) {
            s.unread.extend(b.items().iter().filter(|i| i.kind == Kind::Text).map(|i| i.file.clone()));
        }
        s.unread.extend(self.history.rewritten(b.id(), s.looked, me));
        s.looked = self.clock.now();
    }

    /// The files of texts others changed, that the assistant hasn't been shown since.
    pub(super) fn unread(&self, b: &Board) -> HashSet<String> {
        let me = by();
        let By::Assistant(session) = &me else { return HashSet::new() };
        self.assistants.on(session, b, |s| {
            self.look_through(s, b, &me);
            s.unread.clone()
        }).unwrap_or_default()
    }

    /// The assistant is being shown the whole of these texts, by their files.
    pub fn shown<'a>(&self, b: &Board, files: impl IntoIterator<Item = &'a str>) {
        let me = by();
        let By::Assistant(session) = &me else { return };
        self.assistants.on(session, b, |s| {
            self.look_through(s, b, &me);
            for f in files { s.unread.remove(f); }
        });
    }
}
