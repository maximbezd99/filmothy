//! Reading a video's frames: one ffmpeg decoding from a moment on, fitted to the
//! picture (as YUV, as it's drawn: see pic.rs), with a thread reading a few frames
//! ahead so that decoding goes on while frames are put together. Readers that were
//! used to look at a frame are kept a while (`Sources::video_frame`): looking at
//! frames one after another, as a contact sheet or scrubbing does, reads on instead
//! of starting again.

use super::Fit;
use super::color::bt601_to_709;
use super::pic::{Pic, pic_len};
use super::sources::{Info, Sources};
use crate::media::ffmpeg::{Running, read_full};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc::{Receiver, SyncSender, sync_channel}},
    time::Instant,
};

/// Frames read ahead.
const AHEAD: usize = 2;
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
    /// The pictures: their size, where in the frame they go, and whether they come
    /// with an alpha plane (see-through parts; then they're the frame's size).
    shape: Pic,
}

fn even(v: f64) -> usize {
    ((v / 2.0).round() as usize * 2).max(2)
}

/// Opaque video comes as just its picture, scaled to fit as it's shown (turned,
/// its pixels' shape applied): what's around it is left see-through. Video
/// that may be see-through comes with an alpha plane, padded by ffmpeg.
fn decoding(info: &Info, fit: Fit, (w, h): (u32, u32)) -> Decoding {
    let (fw, fh) = (w as usize, h as usize);
    match (info.probe.shown, info.probe.alpha) {
        (Some((sw, sh)), false) => {
            let (sw, sh) = (sw as f64, sh as f64);
            // (made smaller, bilinear looks the same as bicubic (47 dB apart) and takes a fifth less; made larger, it's softer)
            let how = |k: f64| if k < 1.0 { "bilinear" } else { "bicubic" };
            if fit == Fit::Contain {
                let k = (w as f64 / sw).min(h as f64 / sh);
                // (a shape within 1% of the frame's fills it: no sliver of letterbox from rounding)
                let fill = |p: usize, f: usize| if f - p <= f / 100 + 1 { f } else { p };
                let (pw, ph) = (fill(even(sw * k).min(fw), fw), fill(even(sh * k).min(fh), fh));
                // (where it goes is even, as U and V are halved)
                let at = ((fw - pw) / 4 * 2, (fh - ph) / 4 * 2);
                Decoding { filters: format!("scale={pw}:{ph}:flags={}", how(k)), shape: Pic { size: (pw, ph), at, ..Pic::default() } }
            } else {
                let k = (w as f64 / sw).max(h as f64 / sh);
                let (pw, ph) = (even(sw * k).max(fw), even(sh * k).max(fh));
                Decoding { filters: format!("scale={pw}:{ph}:flags={},crop={w}:{h}", how(k)), shape: Pic { size: (fw, fh), ..Pic::default() } }
            }
        }
        _ => {
            let filters = match fit {
                Fit::Contain => format!("{},format=yuva420p,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0", super::sources::contain_scale((w, h))),
                Fit::Cover => format!("scale={w}:{h}:force_original_aspect_ratio=increase:force_divisible_by=2:flags=bicubic,crop={w}:{h},format=yuva420p"),
            };
            Decoding { filters, shape: Pic { size: (fw, fh), alpha: true, ..Pic::default() } }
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
    pic: Pic,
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
        // (a few threads: more only fight over the cores, and hold more frames; more
        // for a frame wanted now, which may be far from where decoding can start)
        c.args(["-threads", if soon { "4" } else { "2" }, "-filter_threads", "1"]);
        if first > 0 {
            // (just before that frame: ffmpeg starts at the first frame from there on)
            c.args(["-ss", &format!("{:.6}", (info.times[first] - 0.0005).max(0.0))]);
        }
        let d = decoding(&info, fit, size);
        let pix = if d.shape.alpha { "yuva420p" } else { "yuv420p" };
        c.arg("-i").arg(file).args(["-an", "-sn", "-vf", &d.filters, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, "pipe:1"]);
        let mut run = Running::start(c, true)?;
        let mut out = run.out.take().ok_or("ffmpeg gave no output")?;
        let (shape, bt601) = (d.shape, info.probe.bt601);
        let (len, read) = (pic_len(shape.size, shape.alpha), pic_len(shape.size, false) + if shape.alpha { shape.size.0 * shape.size.1 } else { 0 });
        let (tx, frames) = sync_channel::<Vec<u8>>(AHEAD);
        let (spare, back) = sync_channel::<Vec<u8>>(AHEAD + 1);
        let mut made = shape.clone();
        std::thread::spawn(move || {
            loop {
                made.px = back.try_recv().unwrap_or_else(|_| vec![0u8; len]);
                if !read_full(&mut out, &mut made.px[..read]) {
                    break;
                }
                if bt601 {
                    bt601_to_709(&mut made.px, made.size);
                }
                if made.alpha {
                    made.halve_alpha();
                }
                if tx.send(std::mem::take(&mut made.px)).is_err() {
                    break;
                }
            }
        });
        let Ok(px) = frames.recv() else {
            let why = run.finish().err().unwrap_or_else(|| "no frames".into());
            return Err(format!("{}: {why}", file.display()));
        };
        let key = Key { file: file.to_path_buf(), fit, size };
        let pic = Pic { px, ..shape };
        Ok(VideoReader { key, used: Instant::now(), info, frames, spare, pic, at: first, ended: false, _run: run })
    }

    /// The frame on screen `t` seconds into the video (from where it was opened
    /// on: going back isn't possible). Past its end, its last frame.
    pub fn at(&mut self, t: f64) -> &Pic {
        let want = self.info.frame_at(t);
        while self.at < want && !self.ended {
            match self.frames.recv() {
                Ok(f) => {
                    let old = std::mem::replace(&mut self.pic.px, f);
                    let _ = self.spare.try_send(old);
                    self.at += 1;
                }
                Err(_) => self.ended = true,
            }
        }
        self.used = Instant::now();
        &self.pic
    }

    /// The frame read last.
    pub fn pic(&self) -> &Pic {
        &self.pic
    }

    /// Whether reading on soon gets to the frame at `t` (`info`: the file as it is now).
    pub fn reaches(&self, info: &Arc<Info>, t: f64) -> bool {
        let want = info.frame_at(t);
        Arc::ptr_eq(info, &self.info) && want >= self.at && (want - self.at <= READ_ON || self.ended && want == self.at)
    }
}
