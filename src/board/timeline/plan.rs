//! What a timeline shows and plays, worked out for rendering (`render::Plan`).

use super::model::{ClipFit, Timeline, TrackKind};
use crate::board::Kind;
use crate::media::render::{Fit, Layer, Plan, Sound, Visual};
use std::path::PathBuf;

/// What a clip's item is, to render it: its kind, file, and (texts) words.
pub struct Found {
    pub kind: Kind,
    pub path: PathBuf,
    pub text: String,
    pub name: String,
}

/// The plan of `tl`. `find`: a clip's item (by id, or else file). -> the plan,
/// and the clips that can't be rendered and why.
pub fn plan_of(tl: &Timeline, find: &dyn Fn(&str, &str) -> Option<Found>) -> (Plan, Vec<String>) {
    let mut plan = Plan {
        width: tl.width, height: tl.height, fps: tl.fps, background: rgb(&tl.background),
        frames: tl.frame(tl.duration()), layers: vec![], sounds: vec![],
    };
    let mut missing = vec![];
    // (lowest first: the last track is at the bottom)
    for track in tl.tracks.iter().rev().filter(|t| tl.plays(t)) {
        for clip in &track.clips {
            let Some(found) = find(&clip.item, &clip.file) else {
                missing.push(format!("clip {} on {}: its item {} isn't on the board", clip.id, track.name, clip.item));
                continue;
            };
            let (start, frames) = (tl.frame(clip.start), tl.frame(clip.duration).max(1));
            let fit = if clip.fit == ClipFit::Cover { Fit::Cover } else { Fit::Contain };
            if track.kind == TrackKind::Video && !track.hidden {
                let visual = match found.kind {
                    Kind::Video => Some(Visual::Video { file: found.path.clone(), from: clip.from }),
                    Kind::Image if found.path.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")) => {
                        missing.push(format!("clip {} on {}: an SVG can't be rendered", clip.id, track.name));
                        None
                    }
                    Kind::Image => Some(Visual::Still { file: found.path.clone() }),
                    Kind::Text => Some(Visual::Text { text: found.text.clone() }),
                    _ => None,
                };
                plan.layers.extend(visual.map(|visual| Layer { start, frames, visual, fit }));
            }
            let volume = (clip.volume * track.volume) as f32;
            if matches!(found.kind, Kind::Video | Kind::Audio) && !track.muted && volume > 0.0 {
                plan.sounds.push(Sound { file: found.path, from: clip.from, start, frames, volume });
            }
        }
    }
    (plan, missing)
}

fn rgb(c: &str) -> [u8; 3] {
    let v = u32::from_str_radix(c.trim_start_matches('#'), 16).unwrap_or(0);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
