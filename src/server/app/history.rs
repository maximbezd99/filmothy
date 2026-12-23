//! What changed on each board, revision by revision, and who did it: to take it back, and to tell
//! assistants what was changed by others.

use super::AppState;
use crate::board::{Board, Past};
use crate::error::{Error, Result};
use serde::Serialize;
use std::{collections::{HashMap, HashSet, VecDeque}, sync::{Arc, Mutex}};
use utoipa::ToSchema;

/// Per board. Older ones are let go of.
const REVISIONS: usize = 500;
/// Of all boards together, in bytes: about 50,000 changed items.
const KEPT: usize = 100_000_000;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum By {
    /// The app itself: what was generated, or rendered.
    #[default]
    App,
    /// The page, or whoever uses the REST API.
    User,
    /// An assistant, by its session.
    Assistant(String),
}

impl By {
    fn name(&self) -> &'static str {
        match self {
            By::App => "the app",
            By::User => "the user",
            By::Assistant(_) => "another assistant",
        }
    }
}

/// Who's asking for what's being done.
#[derive(Clone, Default)]
pub(super) struct Caller {
    pub by: By,
    /// Id of the board it's about.
    pub board: Option<String>,
}

tokio::task_local! {
    static CALLER: Caller;
}

/// Whatever is changed while `f` runs was changed by `by`.
pub async fn done_by<T>(by: By, f: impl Future<Output = T>) -> T {
    as_caller(Caller { by, board: None }, f).await
}

pub(super) async fn as_caller<T>(c: Caller, f: impl Future<Output = T>) -> T {
    CALLER.scope(c, f).await
}

/// On a task of its own, so that it's finished even if the caller hangs up.
pub async fn seen_through<T: Send + 'static>(f: impl Future<Output = Result<T>> + Send + 'static) -> Result<T> {
    tokio::spawn(as_caller(caller(), f)).await.map_err(|e| Error::internal(e.to_string()))?
}

pub(super) fn caller() -> Caller {
    CALLER.try_with(Clone::clone).unwrap_or_default()
}

pub(super) fn by() -> By {
    caller().by
}

pub(super) fn board_asked() -> Result<String> {
    caller().board.ok_or_else(|| Error::internal("nothing says which board this is about"))
}

struct Step {
    rev: u64,
    by: By,
    past: Arc<Past>,
}

#[derive(Default)]
struct Kept {
    /// What changed before this revision isn't known.
    from: u64,
    revisions: VecDeque<Step>,
    size: usize,
}

impl Kept {
    fn forget_oldest(&mut self) {
        if let Some(old) = self.revisions.pop_front() {
            self.size -= old.past.size();
            self.from = old.rev;
        }
    }
}

/// By the board's id.
#[derive(Default)]
pub struct Log(Mutex<HashMap<String, Kept>>);

/// What others changed since a revision.
struct News {
    /// News when it's known: later than asked for, if that was too long ago.
    from: u64,
    /// What each did, all of it as one change.
    did: Vec<(&'static str, Past)>,
}

#[derive(Default)]
struct Stretch {
    steps: Vec<(u64, By, Arc<Past>)>,
    more: bool,
    known_from: u64,
}

/// Changes to the board, revision by revision.
#[derive(Serialize, ToSchema)]
pub struct ChangesOut {
    /// What to give as `since` to hear what comes after these: the board's revision now, or that of the last one here if
    /// there were more than `limit`.
    pub rev: u64,
    /// With `since`: only what changed after this later revision is known. Revisions are kept while the app runs, about 500.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub known_from: Option<u64>,
    /// Oldest first.
    pub changes: Vec<RevisionOut>,
}

/// A revision, in words.
#[derive(Serialize, ToSchema)]
pub struct RevisionOut {
    pub rev: u64,
    /// `the user` (in the page, or over the REST API), `another assistant`, or `the app` (what was generated or rendered).
    pub by: &'static str,
    pub did: Vec<String>,
}

impl Log {
    /// -> whether it was open before: what other programs did to its files since isn't known.
    pub(super) fn opened(&self, board: &str, rev: u64) -> bool {
        let mut all = self.0.lock().unwrap();
        let again = all.contains_key(board);
        all.entry(board.to_string()).or_insert_with(|| Kept { from: rev, ..Default::default() });
        again
    }

    pub(super) fn note(&self, board: &str, rev: u64, past: Past) {
        let mut all = self.0.lock().unwrap();
        let kept = all.entry(board.to_string()).or_insert_with(|| Kept { from: rev - 1, ..Default::default() });
        kept.size += past.size();
        kept.revisions.push_back(Step { rev, by: by(), past: Arc::new(past) });
        if kept.revisions.len() > REVISIONS {
            kept.forget_oldest();
        }
        // The last change to this board can always be taken back, however large.
        while all.values().map(|k| k.size).sum::<usize>() > KEPT {
            let others = all.iter_mut().filter(|(at, k)| k.revisions.len() > usize::from(*at == board));
            let Some((_, oldest)) = others.min_by_key(|(at, k)| (*at == board, k.revisions[0].rev)) else { break };
            oldest.forget_oldest();
        }
    }

    pub fn past(&self, board: &str, rev: u64) -> Result<Arc<Past>> {
        let all = self.0.lock().unwrap();
        let revisions = all.get(board).map(|k| &k.revisions);
        if let Some(r) = revisions.and_then(|r| r.iter().find(|r| r.rev == rev)) {
            return Ok(r.past.clone());
        }
        let mine: Vec<String> = revisions.into_iter().flatten().rev().filter(|r| r.by == by()).take(8).map(|r| r.rev.to_string()).collect();
        Err(Error::not_found(format!("nothing is known of revision {rev}{}", if mine.is_empty() {
            " (revisions are kept while the app runs, and none is yours)".to_string()
        } else {
            format!(" (your last ones: {})", mine.join(", "))
        })))
    }

    /// Oldest first: those right after `since`, or else the last ones.
    fn some(&self, board: &str, since: Option<u64>, most: usize) -> Stretch {
        let all = self.0.lock().unwrap();
        let Some(kept) = all.get(board) else { return Stretch::default() };
        let from = kept.revisions.partition_point(|r| r.rev <= since.unwrap_or(0));
        let there = kept.revisions.len() - from;
        let skip = if since.is_none() { there.saturating_sub(most) } else { 0 };
        let steps = kept.revisions.iter().skip(from + skip).take(most).map(|r| (r.rev, r.by.clone(), r.past.clone())).collect();
        Stretch { steps, more: since.is_some() && there > most, known_from: kept.from }
    }

    /// `me`: the assistant asking. Its own changes are left out.
    fn since(&self, board: &str, rev: u64, me: &By) -> News {
        let all = self.0.lock().unwrap();
        let Some(kept) = all.get(board) else { return News { from: rev, did: vec![] } };
        let did = [By::User, By::App, By::Assistant(String::new())].iter().filter_map(|who| {
            let mut which = kept.revisions.iter().filter(|r| r.rev > rev && r.by != *me && r.by.name() == who.name()).peekable();
            which.peek()?;
            Some((who.name(), Past::joined(which.map(|r| &*r.past)))).filter(|(_, p)| !p.is_empty())
        }).collect();
        News { from: rev.max(kept.from), did }
    }

    /// The same in words, but for what the app did to the items `named`.
    pub(super) fn lines(&self, b: &Board, since: u64, me: &By, named: &HashSet<u32>) -> Vec<String> {
        let News { from, mut did } = self.since(b.id(), since, me);
        for (_, p) in did.iter_mut().filter(|(who, _)| *who == By::App.name()) {
            p.items.retain(|c| c.after.as_ref().or(c.before.as_ref()).is_none_or(|s| !named.contains(&s.item.n)));
        }
        let mut out: Vec<String> = did.iter().flat_map(|(who, p)| p.lines(b).into_iter().map(move |l| format!("{who} {l}"))).collect();
        if from > since {
            out.insert(0, format!("what changed before revision {from} isn't known any more"));
        }
        out
    }

    /// The files of texts that others than `me` changed since.
    pub(super) fn rewritten(&self, board: &str, rev: u64, me: &By) -> Vec<String> {
        let all = self.0.lock().unwrap();
        let theirs = all.get(board).into_iter().flat_map(|k| &k.revisions).filter(|r| r.rev > rev && r.by != *me);
        theirs.flat_map(|r| {
            let texts = r.past.items.iter().filter_map(|c| c.before.as_ref()).filter(|w| w.text.is_some()).map(|w| w.item.file.clone());
            texts.chain(r.past.outside.iter().cloned())
        }).collect()
    }
}

impl AppState {
    pub async fn revisions(&self, since: Option<u64>, most: usize) -> Result<ChangesOut> {
        self.read(|b| {
            let found = self.history.some(b.id(), since, most);
            let last = found.steps.last().filter(|_| found.more).map(|s| s.0);
            Ok(ChangesOut {
                rev: last.unwrap_or_else(|| self.clock.now()),
                known_from: since.filter(|s| *s < found.known_from).map(|_| found.known_from),
                changes: found.steps.into_iter().map(|(rev, by, past)| RevisionOut { rev, by: by.name(), did: past.lines(b) }).collect(),
            })
        }).await
    }

    /// To whoever is asking.
    pub fn told(&self, b: &Board, since: u64) -> Vec<String> {
        self.history.lines(b, since, &by(), &HashSet::new())
    }
}
