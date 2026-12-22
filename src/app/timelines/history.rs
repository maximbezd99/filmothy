//! Each timeline's last revisions, as they were made through the app (by the page
//! or by an assistant): so that one can be gone back to (undo), and what changed
//! since one can be said. Kept in memory, a bounded number: the last revisions of
//! the timelines changed last.

use crate::board::timeline::Timeline;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use utoipa::ToSchema;

/// One revision: the timeline as it was, and what the edits that made it did.
#[derive(Clone)]
struct Step {
    tl: Timeline,
    did: Vec<String>,
}

/// What a timeline's edits did, revision by revision.
#[derive(Serialize, ToSchema, Clone)]
pub struct Revision {
    pub rev: u64,
    /// What each edit did (empty for the revision it was at when the app first saw it).
    pub did: Vec<String>,
}

/// The last revisions of the timelines changed last (the one changed last, last).
#[derive(Default)]
pub struct History(Mutex<VecDeque<(String, VecDeque<Step>)>>);

impl History {
    /// Revisions kept of a timeline, at most.
    const REVS: usize = 50;
    /// Clips kept of a timeline, at most, over all its revisions (a long timeline has fewer of them kept).
    const CLIPS: usize = 10_000;
    /// Timelines whose revisions are kept.
    const TIMELINES: usize = 16;

    /// Timeline `id` went from `before` to `after`, as `did` says.
    pub fn record(&self, id: &str, before: &Timeline, after: &Timeline, did: &[String]) {
        let mut all = self.0.lock().unwrap();
        let mut steps = match all.iter().position(|(k, _)| k == id) {
            Some(i) => all.remove(i).unwrap().1,
            None => VecDeque::new(),
        };
        // (changed some other way since: what's kept after that is no longer what happened)
        if steps.back().is_none_or(|s| s.tl != *before) {
            steps.retain(|s| s.tl.rev < before.rev);
            steps.push_back(Step { tl: before.clone(), did: vec![] });
        }
        steps.push_back(Step { tl: after.clone(), did: did.to_vec() });
        let clips = |s: &Step| s.tl.tracks.iter().map(|t| t.clips.len()).sum::<usize>();
        while steps.len() > 1 && (steps.len() > Self::REVS || steps.iter().map(clips).sum::<usize>() > Self::CLIPS) {
            steps.pop_front();
        }
        all.push_back((id.to_string(), steps));
        if all.len() > Self::TIMELINES {
            all.pop_front();
        }
    }

    /// Timeline `id` as it was at revision `rev`.
    pub fn at(&self, id: &str, rev: u64) -> Option<Timeline> {
        self.with(id, |steps| steps.iter().find(|s| s.tl.rev == rev).map(|s| s.tl.clone()))
    }

    /// The revisions after `rev`, with what each did.
    pub fn after(&self, id: &str, rev: u64) -> Vec<Revision> {
        self.with(id, |steps| Some(steps.iter().filter(|s| s.tl.rev > rev).map(|s| Revision { rev: s.tl.rev, did: s.did.clone() }).collect())).unwrap_or_default()
    }

    /// Which revisions of `id` are kept, said for an error ("revisions 4 to 9").
    pub fn kept(&self, id: &str) -> String {
        match self.with(id, |steps| Some((steps.front()?.tl.rev, steps.back()?.tl.rev))) {
            Some((a, b)) if a == b => format!("only revision {a} is kept"),
            Some((a, b)) => format!("revisions {a} to {b} are kept"),
            None => "no revisions are kept yet (only those made since the app started are)".into(),
        }
    }

    fn with<T>(&self, id: &str, f: impl FnOnce(&VecDeque<Step>) -> Option<T>) -> Option<T> {
        let all = self.0.lock().unwrap();
        all.iter().find(|(k, _)| k == id).and_then(|(_, steps)| f(steps))
    }
}
