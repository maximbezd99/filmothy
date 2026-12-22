//! Where pictures come from: what's known of each source file (kept, as finding
//! it takes a moment), and ffmpeg decoding them into frames of the size wanted.
//! All that's kept is bounded, by count and by bytes; readers kept unused for a
//! while are let go of (each is an ffmpeg holding frames).

use super::kept::Kept;
use super::pic::Pic;
use super::reader::{Key, VideoReader};
use super::{Fit, Plan};
use crate::media::ffmpeg::{Ffmpeg, Probe, Running, read_full};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime},
};

/// What's known of a source file.
#[derive(Debug)]
pub struct Info {
    pub probe: Probe,
    /// When each of its frames is shown (videos), from its start.
    pub times: Vec<f64>,
}

/// Readers kept after looking at a frame: how many, and for how long unused.
const READERS: usize = 6;
const IDLE: Duration = Duration::from_secs(15);
/// Pictures and title cards kept as drawn, and frames as looked at (JPEGs): how many, how many bytes.
const STILLS: (usize, usize) = (24, 48 << 20);
const FRAMES: (usize, usize) = (32, 8 << 20);
/// Files known, and their frames' times in all.
const KNOWN: (usize, usize) = (500, 4_000_000);

/// What's known of each file, and of which state of it (its length and when it changed).
type Known = HashMap<PathBuf, (u64, SystemTime, Arc<Info>)>;

/// Readers kept, and whether something's letting go of those unused.
type Readers = Mutex<(Vec<VideoReader>, bool)>;

/// Sources looked at so far, while they don't change; and what was made of them
/// lately, to be used again.
pub struct Sources {
    pub ff: Ffmpeg,
    known: Mutex<Known>,
    readers: Arc<Readers>,
    stills: Kept<Pic>,
    /// Frames as looked at (JPEGs: those with nothing left out).
    pub(super) frames: Kept<Vec<u8>>,
}

impl Sources {
    pub fn new(ff: Ffmpeg) -> Sources {
        let (stills, frames) = (Kept::new(STILLS.0, STILLS.1), Kept::new(FRAMES.0, FRAMES.1));
        Sources { ff, known: Mutex::default(), readers: Arc::default(), stills, frames }
    }

    /// One frame of a video, `t` seconds in (reading on with a reader kept from before, if one gets there).
    pub fn video_frame(&self, file: &Path, t: f64, fit: Fit, size: (u32, u32)) -> Result<Pic, String> {
        let info = self.info(file)?;
        let key = Key { file: file.to_path_buf(), fit, size };
        let kept = {
            let mut readers = self.readers.lock().unwrap();
            let i = readers.0.iter().position(|r| r.key == key && r.reaches(&info, t));
            i.map(|i| readers.0.swap_remove(i))
        };
        let mut r = match kept {
            Some(r) => r,
            None => VideoReader::open(self, file, t, fit, size, true)?,
        };
        let frame = r.at(t).clone();
        let mut readers = self.readers.lock().unwrap();
        readers.0.push(r);
        if readers.0.len() > READERS {
            let oldest = readers.0.iter().enumerate().min_by_key(|(_, r)| r.used).map(|(i, _)| i).unwrap();
            readers.0.swap_remove(oldest);
        }
        if !readers.1 {
            readers.1 = true;
            let kept = Arc::downgrade(&self.readers);
            std::thread::spawn(move || let_go(kept));
        }
        Ok(frame)
    }

    /// A picture made once and kept (by `key`, which says what it's of), as drawn.
    fn still(&self, key: String, size: (u32, u32), make: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Arc<Pic>, String> {
        self.stills.get_or(key, || Ok(Pic::of_rgba(&make()?, size)), |p| p.px.len())
    }

    /// A picture file fitted into the frame (kept).
    pub fn image(&self, file: &Path, fit: Fit, size: (u32, u32)) -> Result<Arc<Pic>, String> {
        let meta = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let stamp = meta.modified().ok().and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok()).unwrap_or_default();
        let key = format!("image|{}|{}|{}|{fit:?}|{}x{}", file.display(), meta.len(), stamp.as_nanos(), size.0, size.1);
        self.still(key, size, || still_of_image(&self.ff, file, fit, size))
    }

    /// A title card (kept).
    pub fn card(&self, text: &str, scratch: &Path, size: (u32, u32)) -> Result<Arc<Pic>, String> {
        let key = format!("text|{:016x}|{}x{}", crate::media::hash_bytes(text.as_bytes()), size.0, size.1);
        self.still(key, size, || text_card(&self.ff, text, scratch, size))
    }

    /// What's in a file (looked at again if it changed).
    pub fn info(&self, file: &Path) -> Result<Arc<Info>, String> {
        let meta = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let stamp = (meta.len(), meta.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        if let Some((len, at, info)) = self.known.lock().unwrap().get(file)
            && (*len, *at) == stamp {
                return Ok(info.clone());
            }
        let probe = self.ff.probe(file)?;
        let times = if probe.has_video { self.ff.frame_times(file, probe.start).unwrap_or_default() } else { vec![] };
        let info = Arc::new(Info { probe, times });
        let mut known = self.known.lock().unwrap();
        if known.len() >= KNOWN.0 || known.values().map(|k| k.2.times.len()).sum::<usize>() + info.times.len() > KNOWN.1 {
            known.clear();
        }
        known.insert(file.to_path_buf(), (stamp.0, stamp.1, info.clone()));
        Ok(info)
    }
}

/// Let go of readers kept unused for a while, till there are none (or `Sources` is gone).
fn let_go(kept: Weak<Readers>) {
    loop {
        std::thread::sleep(IDLE / 4);
        let Some(readers) = kept.upgrade() else { return };
        let mut readers = readers.lock().unwrap();
        readers.0.retain(|r| r.used.elapsed() < IDLE);
        if readers.0.is_empty() {
            readers.1 = false;
            return;
        }
    }
}

impl Info {
    /// Which frame is on screen `t` seconds in: the last one that started by then.
    pub fn frame_at(&self, t: f64) -> usize {
        self.times.partition_point(|&s| s <= t + 1e-6).saturating_sub(1)
    }
}

/// ffmpeg's scale filter that fits a picture within `w`×`h`, keeping its shape; one whose shape is
/// within 1% of the frame's fills it (rather than leaving a pixel's sliver of letterbox, from rounding).
pub fn contain_scale((w, h): (u32, u32)) -> String {
    let r = w as f64 / h as f64;
    let near = format!("lte(abs(iw/ih-{r:.6}),{:.6})", r * 0.01);
    format!("scale=w='if({near},{w},if(gt(iw/ih,{r:.6}),{w},-2))':h='if({near},{h},if(gt(iw/ih,{r:.6}),-2,{h}))':flags=bicubic")
}

/// ffmpeg's filters that fit a picture into `w`×`h` (see `Fit`), as RGBA.
pub fn fitting(fit: Fit, (w, h): (u32, u32)) -> String {
    match fit {
        Fit::Contain => format!("format=rgba,{},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x00000000", contain_scale((w, h))),
        Fit::Cover => format!("format=rgba,scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}"),
    }
}

/// A picture file, fitted into the frame.
pub fn still_of_image(ff: &Ffmpeg, file: &Path, fit: Fit, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let mut c = ff.command();
    c.arg("-i").arg(file).args(["-vf", &fitting(fit, size), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
    read_one(c, size, file)
}

/// Words, white on a see-through card the size of the frame: in the middle,
/// in lines that fit, sized to the frame's height. (The page shows this same
/// card, so it reads the same in the preview.)
pub fn text_card(ff: &Ffmpeg, text: &str, scratch: &Path, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let (w, h) = size;
    let font = (h as f64 / 12.0).max(8.0);
    let per_line = ((w as f64 * 0.86) / (font * 0.55)).floor().max(4.0) as usize;
    let wrapped = wrap(text.trim(), per_line);
    let words = scratch.join(format!("card-{:016x}.txt", crate::media::hash_bytes(format!("{wrapped}{w}x{h}").as_bytes())));
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    std::fs::write(&words, &wrapped).map_err(|e| e.to_string())?;
    let draw = format!(
        "drawtext=textfile='{}':fontcolor=white:fontsize={font:.0}:line_spacing={:.0}:x=(w-text_w)/2:y=(h-text_h)/2:shadowcolor=black@0.55:shadowx={s}:shadowy={s}",
        words.display().to_string().replace('\\', "/").replace(':', "\\:").replace('\'', "\\'"), font * 0.25, s = (font / 14.0).ceil(),
    );
    let mut c = ff.command();
    c.args(["-f", "lavfi", "-i", &format!("color=c=black@0.0:s={w}x{h}:d=1,format=rgba"), "-vf", &draw, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
    let out = read_one(c, size, &words);
    let _ = std::fs::remove_file(&words);
    out
}

/// Text broken into lines of about `per` characters, at spaces.
fn wrap(text: &str, per: usize) -> String {
    let mut out = vec![];
    for para in text.lines() {
        let mut line = String::new();
        for word in para.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > per {
                out.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        out.push(line);
    }
    out.join("\n")
}

fn read_one(c: Command, (w, h): (u32, u32), what: &Path) -> Result<Vec<u8>, String> {
    let mut run = Running::start(c, true)?;
    let mut frame = vec![0u8; w as usize * h as usize * 4];
    let ok = read_full(run.out.as_mut().unwrap(), &mut frame);
    let done = run.finish();
    if !ok {
        return Err(format!("{}: {}", what.display(), done.err().unwrap_or_else(|| "nothing came out".into())));
    }
    Ok(frame)
}

impl Plan {
    /// The picture size for a render `max_w` wide at most (0: full size).
    pub fn out_size(&self, max_w: u32) -> (u32, u32) {
        if max_w == 0 { (self.width & !1, self.height & !1) } else { self.size_within(max_w) }
    }
}
