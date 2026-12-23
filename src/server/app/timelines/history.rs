//! The last revisions of timelines, kept in memory: to undo to, and to say what changed since.

use crate::board::timeline::Timeline;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use utoipa::ToSchema;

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

/// By timeline id, the one changed last at the end.
#[derive(Default)]
pub struct History(Mutex<VecDeque<(String, VecDeque<Step>)>>);

impl History {
    const REVS: usize = 50;
    /// Over all of a timeline's revisions.
    const CLIPS: usize = 10_000;
    const TIMELINES: usize = 16;

    pub fn record(&self, id: &str, before: &Timeline, after: &Timeline, did: &[String]) {
        let mut all = self.0.lock().unwrap();
        let mut steps = match all.iter().position(|(k, _)| k == id) {
            Some(i) => all.remove(i).unwrap().1,
            None => VecDeque::new(),
        };
        // Changed some other way since: the later steps aren't its past any more.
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

    pub fn at(&self, id: &str, rev: u64) -> Option<Timeline> {
        self.with(id, |steps| steps.iter().find(|s| s.tl.rev == rev).map(|s| s.tl.clone()))
    }

    pub fn after(&self, id: &str, rev: u64) -> Vec<Revision> {
        self.with(id, |steps| Some(steps.iter().filter(|s| s.tl.rev > rev).map(|s| Revision { rev: s.tl.rev, did: s.did.clone() }).collect()))
            .unwrap_or_default()
    }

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
