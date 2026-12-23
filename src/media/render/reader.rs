use super::Fit;
use super::color::bt601_to_709;
use super::pic::{Pic, pic_len};
use crate::media::ffmpeg::{Ffmpeg, Probe, Running, read_full};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc::{Receiver, SyncSender, sync_channel}},
    time::Instant,
};

#[derive(Debug)]
pub struct Info {
    pub probe: Probe,
    pub times: Vec<f64>,
}

impl Info {
    pub fn frame_at(&self, t: f64) -> usize {
        self.times.partition_point(|&s| s <= t + 1e-6).saturating_sub(1)
    }
}

const AHEAD: usize = 2;
/// Frames read past at most to reach the one wanted, rather than starting again.
const READ_ON_FRAMES: usize = 30;

#[derive(Clone, PartialEq, Debug)]
pub struct Key {
    pub file: PathBuf,
    pub fit: Fit,
    pub size: (u32, u32),
}

struct Decoding {
    filters: String,
    shape: Pic,
}

fn even(v: f64) -> usize {
    ((v / 2.0).round() as usize * 2).max(2)
}

/// Opaque video comes as just its picture, placed by `at`; video with alpha comes padded to the frame.
fn decoding(info: &Info, fit: Fit, (w, h): (u32, u32)) -> Decoding {
    let (fw, fh) = (w as usize, h as usize);
    match (info.probe.shown, info.probe.alpha) {
        (Some((sw, sh)), false) => {
            let (sw, sh) = (sw as f64, sh as f64);
            // Made smaller, bilinear looks the same as bicubic (47 dB) and takes a fifth less; made larger, it's softer.
            let how = |k: f64| if k < 1.0 { "bilinear" } else { "bicubic" };
            if fit == Fit::Contain {
                let k = (w as f64 / sw).min(h as f64 / sh);
                // A shape within 1% of the frame's fills it: no sliver of letterbox from rounding.
                let fill = |p: usize, f: usize| if f - p <= f / 100 + 1 { f } else { p };
                let (pw, ph) = (fill(even(sw * k).min(fw), fw), fill(even(sh * k).min(fh), fh));
                // Even, as U and V are halved.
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
                Fit::Contain => format!("{},format=yuva420p,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0", contain_scale((w, h))),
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
    pic: Pic,
    /// The number of `pic` in the source.
    at: usize,
    run: Option<Running>,
    failed: Option<String>,
}

impl VideoReader {
    pub fn open(ff: &Ffmpeg, info: Arc<Info>, key: Key, t: f64, needed_now: bool) -> Result<VideoReader, String> {
        let file = &key.file;
        if info.times.is_empty() {
            return Err(format!("{} has no picture", file.display()));
        }
        let first = info.frame_at(t);
        let mut c = ff.command();
        // More threads only fight over the cores, but a frame wanted now may be far from where decoding can start.
        c.args(["-threads", if needed_now { "4" } else { "2" }, "-filter_threads", "1"]);
        if first > 0 {
            // Just before that frame: ffmpeg starts at the first one from there on.
            c.args(["-ss", &format!("{:.6}", (info.times[first] - 0.0005).max(0.0))]);
        }
        let d = decoding(&info, key.fit, key.size);
        let pix = if d.shape.alpha { "yuva420p" } else { "yuv420p" };
        c.arg("-i").arg(file).args(["-an", "-sn", "-vf", &d.filters, "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", pix, "pipe:1"]);
        let mut run = Running::with_output(c)?;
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
        let pic = Pic { px, ..shape };
        Ok(VideoReader { key, used: Instant::now(), info, frames, spare, pic, at: first, run: Some(run), failed: None })
    }

    /// `t` only goes onward; past the end, it stays on the last frame.
    pub fn at(&mut self, t: f64) -> &Pic {
        let want = self.info.frame_at(t);
        while self.at < want && self.run.is_some() {
            match self.frames.recv() {
                Ok(f) => {
                    let old = std::mem::replace(&mut self.pic.px, f);
                    let _ = self.spare.try_send(old);
                    self.at += 1;
                }
                Err(_) => {
                    let ended = self.run.take().map_or(Ok(()), Running::finish);
                    self.failed = ended.err().map(|e| format!("{}: {e}", self.key.file.display()));
                }
            }
        }
        self.used = Instant::now();
        &self.pic
    }

    pub fn pic(&self) -> &Pic {
        &self.pic
    }

    /// Said once; the last frame is shown from then on.
    pub fn failure(&mut self) -> Option<String> {
        self.failed.take()
    }

    pub fn reaches(&self, info: &Arc<Info>, t: f64) -> bool {
        let want = info.frame_at(t);
        // A file that changed has a new `Info`.
        Arc::ptr_eq(info, &self.info) && want >= self.at && (want - self.at <= READ_ON_FRAMES || self.run.is_none() && want == self.at)
    }
}

/// A shape within 1% of the frame's fills it, as in `decoding`.
pub fn contain_scale((w, h): (u32, u32)) -> String {
    let r = w as f64 / h as f64;
    let near = format!("lte(abs(iw/ih-{r:.6}),{:.6})", r * 0.01);
    format!("scale=w='if({near},{w},if(gt(iw/ih,{r:.6}),{w},-2))':h='if({near},{h},if(gt(iw/ih,{r:.6}),-2,{h}))':flags=bicubic")
}
