//! Reading a video's frames: one ffmpeg decoding from a moment on, fitted to the
//! picture, with a thread reading a few frames ahead so that decoding goes on
//! while frames are put together. Readers that were used to look at a frame are
//! kept a while (`Sources::video_frame`): looking at frames one after another,
//! as a contact sheet or scrubbing does, reads on instead of starting again.

use super::Fit;
use super::color::{yuv_len, yuv420_to_rgba};
use super::sources::{Info, Sources};
use crate::media::ffmpeg::{Running, read_full};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc::{Receiver, SyncSender, sync_channel}},
    time::Instant,
};

/// Frames read ahead.
const AHEAD: usize = 3;
/// How many frames a kept reader may read on to get to the one wanted (rather than start again).
const READ_ON: usize = 30;

/// What a reader reads: which file (as it is now), fitted how, to which size.
#[derive(Clone, PartialEq, Debug)]
pub struct Key {
    pub file: PathBuf,
    pub fit: Fit,
    pub size: (u32, u32),
}

/// How a video's frames come from ffmpeg to fit into the frame (see `Fit`).
struct Decoding {
    /// ffmpeg's filters.
    filters: String,
    /// The pictures' size, and where in the frame they go.
    size: (usize, usize),
    at: (usize, usize),
    /// They come with an alpha plane (see-through parts), the frame's size.
    alpha: bool,
}

fn even(v: f64) -> usize {
    ((v / 2.0).round() as usize * 2).max(2)
}

/// Opaque video comes as just its picture, scaled to fit as it's shown (turned,
/// its pixels' shape applied): what's around it is left see-through here. Video
/// that may be see-through comes with an alpha plane, padded by ffmpeg.
fn decoding(info: &Info, fit: Fit, (w, h): (u32, u32)) -> Decoding {
    let (fw, fh) = (w as usize, h as usize);
    match (info.probe.shown, info.probe.alpha) {
        (Some((sw, sh)), false) => {
            let (sw, sh) = (sw as f64, sh as f64);
            if fit == Fit::Contain {
                let k = (w as f64 / sw).min(h as f64 / sh);
                // (a shape within 1% of the frame's fills it: no sliver of letterbox from rounding)
                let fill = |p: usize, f: usize| if f - p <= f / 100 + 1 { f } else { p };
                let (pw, ph) = (fill(even(sw * k).min(fw), fw), fill(even(sh * k).min(fh), fh));
                Decoding { filters: format!("scale={pw}:{ph}:flags=bicubic"), size: (pw, ph), at: ((fw - pw) / 2, (fh - ph) / 2), alpha: false }
            } else {
                let k = (w as f64 / sw).max(h as f64 / sh);
                let (pw, ph) = (even(sw * k).max(fw), even(sh * k).max(fh));
                Decoding { filters: format!("scale={pw}:{ph}:flags=bicubic,crop={w}:{h}"), size: (fw, fh), at: (0, 0), alpha: false }
            }
        }
        _ => {
            let filters = match fit {
                Fit::Contain => format!("{},format=yuva420p,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0", super::sources::contain_scale((w, h))),
                Fit::Cover => format!("scale={w}:{h}:force_original_aspect_ratio=increase:force_divisible_by=2:flags=bicubic,crop={w}:{h},format=yuva420p"),
            };
            Decoding { filters, size: (fw, fh), at: (0, 0), alpha: true }
        }
    }
}

pub struct VideoReader {
    pub key: Key,
    pub used: Instant,
    info: Arc<Info>,
    frames: Receiver<Vec<u8>>,
    spare: SyncSender<Vec<u8>>,
    /// The frame read last, and which of the source's frames it is.
    frame: Vec<u8>,
    at: usize,
    ended: bool,
    _run: Running,
}

impl VideoReader {
    /// Start reading `file` at `t` seconds in; `soon`: for a frame wanted now (fewer
    /// decoding threads: with many, the first frame takes longer to come).
    pub fn open(sources: &Sources, file: &Path, t: f64, fit: Fit, size: (u32, u32), soon: bool) -> Result<VideoReader, String> {
        let info = sources.info(file)?;
        if info.times.is_empty() {
            return Err(format!("{} has no picture", file.display()));
        }
        let first = info.frame_at(t);
        let mut c = sources.ff.command();
        if soon {
            c.args(["-threads", "4"]);
        }
        if first > 0 {
            // (just before that frame: ffmpeg starts at the first frame from there on)
            c.args(["-ss", &format!("{:.6}", (info.times[first] - 0.0005).max(0.0))]);
        }
        // (as YUV, turned into RGB here: quicker than ffmpeg does it, and in the colours the source is in)
        let d = decoding(&info, fit, size);
        let pix = if d.alpha { "yuva420p" } else { "yuv420p" };
        c.arg("-i").arg(file).args(["-an", "-sn", "-vf", &d.filters, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, "pipe:1"]);
        let mut run = Running::start(c, true)?;
        let mut out = run.out.take().ok_or("ffmpeg gave no output")?;
        let (fw, fh, bt601) = (size.0 as usize, size.1 as usize, info.probe.bt601);
        let (tx, frames) = sync_channel::<Vec<u8>>(AHEAD);
        let (spare, back) = sync_channel::<Vec<u8>>(AHEAD + 2);
        std::thread::spawn(move || {
            let mut raw = vec![0u8; yuv_len(d.size, d.alpha)];
            loop {
                // (what's around the picture stays see-through: it's never written)
                let mut buf = back.try_recv().unwrap_or_else(|_| vec![0u8; fw * fh * 4]);
                if !read_full(&mut out, &mut raw) {
                    break;
                }
                yuv420_to_rgba(&raw, d.size, d.alpha, bt601, &mut buf, fw, d.at);
                if tx.send(buf).is_err() {
                    break;
                }
            }
        });
        let Ok(frame) = frames.recv() else {
            let why = run.finish().err().unwrap_or_else(|| "no frames".into());
            return Err(format!("{}: {why}", file.display()));
        };
        let key = Key { file: file.to_path_buf(), fit, size };
        Ok(VideoReader { key, used: Instant::now(), info, frames, spare, frame, at: first, ended: false, _run: run })
    }

    /// The frame on screen `t` seconds into the video (from where it was opened
    /// on: going back isn't possible). Past its end, its last frame.
    pub fn at(&mut self, t: f64) -> &[u8] {
        let want = self.info.frame_at(t);
        while self.at < want && !self.ended {
            match self.frames.recv() {
                Ok(f) => {
                    let old = std::mem::replace(&mut self.frame, f);
                    let _ = self.spare.try_send(old);
                    self.at += 1;
                }
                Err(_) => self.ended = true,
            }
        }
        self.used = Instant::now();
        &self.frame
    }

    /// Whether reading on soon gets to the frame at `t` (`info`: the file as it is now).
    pub fn reaches(&self, info: &Arc<Info>, t: f64) -> bool {
        let want = info.frame_at(t);
        Arc::ptr_eq(info, &self.info) && want >= self.at && (want - self.at <= READ_ON || self.ended && want == self.at)
    }
}
