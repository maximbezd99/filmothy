//! A whole timeline checked, as it's given (replacing one) or found in its file:
//! everything the edits keep true, made true or refused.

use super::model::Timeline;
use super::ops::{color, level, size};
use super::place::{Source, check_clip};
use crate::error::{Error, Result};
use std::collections::HashSet;

/// `tl` as it may be kept. `find`: an item on the board (by id, or else its
/// file). A clip whose item is gone is kept only if it was there already (in `before`).
pub fn checked(mut tl: Timeline, find: &dyn Fn(&str, &str) -> Option<Source>, before: Option<&Timeline>) -> Result<Timeline> {
    (tl.width, tl.height) = (size(tl.width)?, size(tl.height)?);
    if !(1..=120).contains(&tl.fps) {
        return Err(Error::invalid("fps is 1 to 120"));
    }
    tl.background = color(&tl.background)?;
    let mut ids = HashSet::new();
    for t in 0..tl.tracks.len() {
        let track = &mut tl.tracks[t];
        track.name = track.name.trim().chars().take(40).collect();
        track.volume = level(track.volume)?;
        if track.id.trim().is_empty() || !ids.insert(track.id.clone()) {
            let id = tl.new_id('t');
            ids.insert(id.clone());
            tl.tracks[t].id = id;
        }
        if tl.tracks[t].name.is_empty() {
            tl.tracks[t].name = tl.tracks[t].id.to_uppercase();
        }
    }
    for t in 0..tl.tracks.len() {
        for c in 0..tl.tracks[t].clips.len() {
            check_one(&mut tl, t, c, find, before, &mut ids)?;
        }
        let eps = super::place::slack(&tl);
        let track = &mut tl.tracks[t];
        track.clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        if let Some(w) = track.clips.windows(2).find(|w| w[1].start < w[0].end() - eps) {
            return Err(Error::invalid(format!("clips {} and {} overlap on track {}", w[0].id, w[1].id, track.id)));
        }
    }
    Ok(tl)
}

fn check_one(tl: &mut Timeline, t: usize, c: usize, find: &dyn Fn(&str, &str) -> Option<Source>, before: Option<&Timeline>, ids: &mut HashSet<String>) -> Result<()> {
    let mut clip = tl.tracks[t].clips[c].clone();
    if clip.id.trim().is_empty() || !ids.insert(clip.id.clone()) {
        clip.id = tl.new_id('c');
        ids.insert(clip.id.clone());
    }
    clip.volume = level(clip.volume)?;
    match find(&clip.item, &clip.file) {
        Some(src) => check_clip(tl, &mut clip, &src, tl.tracks[t].kind).map_err(|e| Error::new(e.kind, format!("clip {}: {}", clip.id, e.msg)))?,
        None => {
            let kept = before.is_some_and(|b| b.tracks.iter().flat_map(|t| &t.clips).any(|o| o.id == clip.id && o.item == clip.item));
            if !kept {
                return Err(Error::invalid(format!("clip {}: there's no item \"{}\" on the board", clip.id, clip.item)));
            }
        }
    }
    tl.tracks[t].clips[c] = clip;
    Ok(())
}
