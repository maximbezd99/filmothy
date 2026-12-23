use super::{AppState, Shared};
use crate::board::{Keyframe, frames_folder};
use crate::error::ErrorKind;
use crate::media::keyframes;
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::Mutex};
use tokio::sync::Notify;

#[derive(Default)]
pub struct Keyframes {
    /// By the board's id.
    busy: Mutex<HashMap<String, HashSet<String>>>,
    wake: Notify,
}

impl Keyframes {
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

pub fn start(s: &Shared) {
    for _ in 0..workers() {
        let s = s.clone();
        tokio::spawn(async move {
            loop {
                s.keyframes.wake.notified().await;
                while let Some((board, root, video)) = s.next_video().await {
                    // A wake rouses one worker: each passes it on.
                    s.keyframes.wake();
                    s.take_frames(&board, root, &video).await;
                }
            }
        });
    }
}

impl AppState {
    async fn next_video(&self) -> Option<(String, PathBuf, String)> {
        let app = self.app.lock().await;
        let mut busy = self.keyframes.busy.lock().unwrap();
        app.in_memory().into_iter().map(|l| &l.board).filter(|b| b.wants_frames()).find_map(|b| {
            let busy = busy.entry(b.id().to_string()).or_default();
            let video = b.needs_frames(busy)?;
            busy.insert(video.clone());
            Some((b.id().to_string(), b.root().to_path_buf(), video))
        })
    }

    async fn take_frames(&self, board: &str, root: PathBuf, video: &str) {
        let v = video.to_string();
        let taken = tokio::task::spawn_blocking(move || take_for_board(&root, &v)).await
            .unwrap_or_else(|_| Err("decoding stopped".into()))
            .unwrap_or_else(|e| {
                eprintln!("No keyframes from {video}: {e}");
                (vec![], None)
            });
        let kept = self.on_board(board, |b| { b.set_frames(video, taken.0, taken.1); Ok(()) }).await;
        if let Some(busy) = self.keyframes.busy.lock().unwrap().get_mut(board) {
            busy.remove(video);
        }
        if let Some(e) = kept.err().filter(|e| e.kind != ErrorKind::NotFound) {
            eprintln!("Couldn't keep the keyframes of {video}: {e}");
        }
    }
}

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
