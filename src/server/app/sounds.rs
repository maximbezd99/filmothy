use super::{AppState, Shared};
use crate::board::{Kind, timeline::Op};
use crate::error::Result;
use crate::media::ffmpeg::Running;
use std::{collections::BTreeMap, io::Read, path::Path};
use tokio::sync::Notify;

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
    /// Finds the lengths of sounds that were just added, for the clips to be made of them.
    pub(super) async fn know_lengths(&self, ops: &[Op]) -> Result<()> {
        let of = |op: &Op| match op { Op::AddClip { item, .. } | Op::UpdateClip { item: Some(item), .. } => Some(item.clone()), _ => None };
        let items: Vec<String> = ops.iter().filter_map(of).collect();
        let unknown = self.read(|b| Ok(items.iter().filter_map(|k| b.find_item(k).ok())
            .filter(|i| i.kind == Kind::Audio && i.seconds.is_none()).map(|i| (i.file.clone(), b.root().join(&i.file))).collect::<BTreeMap<_, _>>())).await?;
        let Ok(media) = self.media() else { return Ok(()) };
        for (file, path) in unknown {
            let media = media.clone();
            let probed = tokio::task::spawn_blocking(move || media.ff.probe(&path).ok().and_then(|p| p.seconds)).await;
            if let Ok(Some(t)) = probed {
                self.write(|b| { b.set_seconds(&file, t); Ok(()) }).await?;
            }
        }
        Ok(())
    }

    async fn hear_one(&self) -> bool {
        let Ok(media) = self.media() else { return false };
        let media = media.clone();
        let next = {
            let app = self.app.lock().await;
            app.in_memory().into_iter().find_map(|l| Some((l.board.id().to_string(), l.board.root().to_path_buf(), l.board.sound_without_wave()?)))
        };
        let Some((id, root, file)) = next else { return false };
        let path = root.join(&file);
        let heard = tokio::task::spawn_blocking(move || {
            let seconds = media.ff.probe(&path).ok().and_then(|p| p.seconds);
            (seconds, waveform(&media.ff, &path).unwrap_or_else(|e| { eprintln!("No waveform for {}: {e}", path.display()); vec![0; BARS] }))
        }).await;
        let Ok((seconds, wave)) = heard else { return false };
        self.on_board(&id, |b| { b.set_sound(&file, seconds, wave); Ok(()) }).await.is_ok()
    }
}

/// `BARS` peaks, 255 being the loudest.
fn waveform(ff: &crate::media::ffmpeg::Ffmpeg, file: &Path) -> std::result::Result<Vec<u8>, String> {
    let mut c = ff.command();
    c.arg("-i").arg(file).args(["-vn", "-ac", "1", "-ar", "2000", "-f", "f32le", "pipe:1"]);
    let mut run = Running::with_output(c)?;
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
