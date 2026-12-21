//! Taking videos' keyframes in the background: a few workers, woken whenever
//! the board changes, each taking the newest video that has none yet.

use super::{AppState, Shared};
use crate::board::{Keyframe, frames_folder};
use crate::error::Kind;
use crate::media::keyframes;
use std::{collections::HashSet, path::Path, sync::Mutex};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Keyframes {
    /// Video files being worked on now.
    busy: Mutex<HashSet<String>>,
    /// Told when there may be work.
    wake: Notify,
}

impl Keyframes {
    /// There may be a video to take keyframes from.
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

/// Videos worked on at once (each on one thread).
fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

/// Start the workers: from then on videos get their keyframes.
pub fn start(s: &Shared) {
    for _ in 0..workers() {
        let s = s.clone();
        tokio::spawn(async move {
            loop {
                s.keyframes.wake.notified().await;
                while let Some((root, video)) = s.next_video().await {
                    // (another worker may take the one after)
                    s.keyframes.wake();
                    s.take_frames(&root, &video).await;
                }
            }
        });
    }
}

impl AppState {
    /// The next video to work on (it's then busy), and its board's folder.
    async fn next_video(&self) -> Option<(std::path::PathBuf, String)> {
        let app = self.app.lock().await;
        let b = &app.open.as_ref()?.board;
        if !b.wants_frames() {
            return None;
        }
        let mut busy = self.keyframes.busy.lock().unwrap();
        let video = b.needs_frames(&busy)?;
        busy.insert(video.clone());
        Some((b.root().to_path_buf(), video))
    }

    /// Take a video's keyframes, and keep them on its board (if it's still open).
    async fn take_frames(&self, root: &Path, video: &str) {
        let (r, v) = (root.to_path_buf(), video.to_string());
        let taken = tokio::task::spawn_blocking(move || take_for_board(&r, &v)).await
            .unwrap_or_else(|_| Err("decoding stopped".into()))
            .unwrap_or_else(|e| {
                eprintln!("No keyframes from {video}: {e}");
                (vec![], None)
            });
        let kept = self.write(|b| {
            if b.root() == root {
                b.set_frames(video, taken.0, taken.1);
            }
            Ok(())
        }).await;
        self.keyframes.busy.lock().unwrap().remove(video);
        // (none: the board was closed meanwhile)
        if let Some(e) = kept.err().filter(|e| e.kind != Kind::NoBoard) {
            eprintln!("Couldn't keep the keyframes of {video}: {e}");
        }
    }
}

/// Keyframes of a video on a board, in the board's frames folder, and the
/// poster among them.
fn take_for_board(root: &Path, video: &str) -> Result<(Vec<Keyframe>, Option<String>), String> {
    let folder = frames_folder(video);
    let (stills, poster) = keyframes::take(&root.join(video), &root.join(&folder))?;
    let frames: Vec<Keyframe> = stills.iter().map(|(t, p)| Keyframe {
        t: (t * 1000.0).round() / 1000.0,
        file: format!("{folder}/{}", p.file_name().unwrap().to_string_lossy()),
    }).collect();
    let poster = frames.get(poster).map(|f| f.file.clone());
    Ok((frames, poster))
}
