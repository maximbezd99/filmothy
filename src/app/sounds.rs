//! Sounds' lengths and waveforms, found in the background (with ffmpeg) for
//! every sound on the open board that hasn't got them yet.

use super::{AppState, Shared};
use crate::media::ffmpeg::Running;
use std::{io::Read, path::Path};
use tokio::sync::Notify;

/// How many bars a waveform has.
const BARS: usize = 96;

#[derive(Default)]
pub struct Sounds {
    wake: Notify,
}

impl Sounds {
    pub fn wake(&self) {
        self.wake.notify_one();
    }
}

pub fn start(s: &Shared) {
    let s = s.clone();
    tokio::spawn(async move {
        loop {
            s.sounds.wake.notified().await;
            while s.hear_one().await {}
        }
    });
}

impl AppState {
    /// Find one sound's length and waveform. -> whether there was one to do.
    async fn hear_one(&self) -> bool {
        let Ok(media) = self.media() else { return false };
        let media = media.clone();
        let Ok(Some((root, file))) = self.read(|b| Ok(b.sounds_unheard().into_iter().next().map(|f| (b.root().to_path_buf(), f)))).await else { return false };
        let path = root.join(&file);
        let heard = tokio::task::spawn_blocking(move || {
            let seconds = media.ff.probe(&path).ok().and_then(|p| p.seconds);
            (seconds, waveform(&media.ff, &path).unwrap_or_else(|e| { eprintln!("No waveform for {}: {e}", path.display()); vec![0; BARS] }))
        }).await;
        let Ok((seconds, wave)) = heard else { return false };
        self.write(|b| { if b.root() == root { b.set_sound(&file, seconds, wave) } Ok(()) }).await.is_ok()
    }
}

/// How loud a sound is along its length: the loudest moment of each of `BARS` stretches, 0–255.
fn waveform(ff: &crate::media::ffmpeg::Ffmpeg, file: &Path) -> Result<Vec<u8>, String> {
    let mut c = ff.command();
    c.arg("-i").arg(file).args(["-vn", "-ac", "1", "-ar", "2000", "-f", "f32le", "pipe:1"]);
    let mut run = Running::start(c, true)?;
    let mut bytes = vec![];
    run.out.as_mut().unwrap().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    run.finish()?;
    let samples: Vec<f32> = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b).abs()).collect();
    if samples.is_empty() {
        return Ok(vec![0; BARS]);
    }
    let per = samples.len().div_ceil(BARS);
    let peaks: Vec<f32> = samples.chunks(per).map(|c| c.iter().fold(0f32, |m, v| m.max(*v))).collect();
    let top = peaks.iter().fold(1e-6f32, |m, v| m.max(*v));
    Ok(peaks.iter().map(|p| ((p / top).sqrt() * 255.0).round() as u8).chain(std::iter::repeat(0)).take(BARS).collect())
}
