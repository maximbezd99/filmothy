use super::Fit;
use super::lru::Lru;
use super::pic::Pic;
use super::reader::{Info, Key, VideoReader, contain_scale};
use crate::media::ffmpeg::{Ffmpeg, Running, read_full};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime},
};

const READERS: usize = 6;
const IDLE: Duration = Duration::from_secs(15);
// At most: how many, how many bytes.
const STILLS: (usize, usize) = (24, 48 << 20);
const FRAMES: (usize, usize) = (32, 8 << 20);
// At most: how many files, how many frames' times.
const KNOWN: (usize, usize) = (500, 4_000_000);

/// (length, modified, info), by file.
type Known = HashMap<PathBuf, (u64, SystemTime, Arc<Info>)>;

/// Readers kept, and whether `let_go` is running.
type Readers = Mutex<(Vec<VideoReader>, bool)>;

pub struct Sources {
    pub ff: Ffmpeg,
    known: Mutex<Known>,
    readers: Arc<Readers>,
    stills: Lru<Pic>,
    pub(super) frames: Lru<Vec<u8>>,
}

impl Sources {
    pub fn new(ff: Ffmpeg) -> Sources {
        let (stills, frames) = (Lru::new(STILLS.0, STILLS.1), Lru::new(FRAMES.0, FRAMES.1));
        Sources { ff, known: Mutex::default(), readers: Arc::default(), stills, frames }
    }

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
            None => VideoReader::open(&self.ff, info, key, t, true)?,
        };
        let frame = r.at(t).clone();
        if let Some(why) = r.failure() {
            return Err(why);
        }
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

    /// Ends the ffmpegs kept for the next frame: each has its video open.
    pub fn close(&self) {
        self.readers.lock().unwrap().0.clear();
    }

    fn still(&self, key: String, size: (u32, u32), make: impl FnOnce() -> Result<Vec<u8>, String>) -> Result<Arc<Pic>, String> {
        self.stills.get_or(key, || Ok(Pic::of_rgba(&make()?, size)), |p| p.px.len())
    }

    pub fn image(&self, file: &Path, fit: Fit, size: (u32, u32)) -> Result<Arc<Pic>, String> {
        let meta = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let stamp = meta.modified().ok().and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok()).unwrap_or_default();
        let key = format!("image|{}|{}|{}|{fit:?}|{}x{}", file.display(), meta.len(), stamp.as_nanos(), size.0, size.1);
        self.still(key, size, || still_of_image(&self.ff, file, fit, size))
    }

    pub fn card(&self, text: &str, scratch: &Path, size: (u32, u32)) -> Result<Arc<Pic>, String> {
        let key = format!("text|{:016x}|{}x{}", crate::media::hash_bytes(text.as_bytes()), size.0, size.1);
        self.still(key, size, || text_card(&self.ff, text, scratch, size))
    }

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

fn fitting(fit: Fit, (w, h): (u32, u32)) -> String {
    match fit {
        Fit::Contain => format!("format=rgba,{},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=0x00000000", contain_scale((w, h))),
        Fit::Cover => format!("format=rgba,scale={w}:{h}:force_original_aspect_ratio=increase:flags=bicubic,crop={w}:{h}"),
    }
}

fn still_of_image(ff: &Ffmpeg, file: &Path, fit: Fit, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let mut c = ff.command();
    c.arg("-i").arg(file).args(["-vf", &fitting(fit, size), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
    read_one(c, size, file)
}

fn text_card(ff: &Ffmpeg, text: &str, scratch: &Path, size: (u32, u32)) -> Result<Vec<u8>, String> {
    let (w, h) = size;
    let font = (h as f64 / 12.0).max(8.0);
    let per_line = ((w as f64 * 0.86) / (font * 0.55)).floor().max(4.0) as usize;
    let wrapped = wrap(text.trim(), per_line);
    let name = format!("card-{:016x}.txt", crate::media::hash_bytes(format!("{wrapped}{w}x{h}").as_bytes()));
    let words = scratch.join(&name);
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    std::fs::write(&words, &wrapped).map_err(|e| e.to_string())?;
    let draw = format!(
        concat!(
            "drawtext=textfile={name}:expansion=none:fontcolor=white:fontsize={font:.0}:line_spacing={:.0}:x=(w-text_w)/2:y=(h-text_h)/2",
            ":shadowcolor=black@0.55:shadowx={s}:shadowy={s}",
        ),
        font * 0.25, s = (font / 14.0).ceil(), font = font, name = name,
    );
    let mut c = ff.command();
    // By its name alone: a filter can't be told every path (`Bob's board`, `C:\`).
    c.current_dir(scratch);
    c.args(["-f", "lavfi", "-i", &format!("color=c=black@0.0:s={w}x{h}:d=1,format=rgba"), "-vf", &draw]);
    c.args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]);
    let out = read_one(c, size, &words);
    let _ = std::fs::remove_file(&words);
    out
}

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
    let mut run = Running::with_output(c)?;
    let mut frame = vec![0u8; w as usize * h as usize * 4];
    let ok = read_full(run.out.as_mut().unwrap(), &mut frame);
    let done = run.finish();
    if !ok {
        return Err(format!("{}: {}", what.display(), done.err().unwrap_or_else(|| "nothing came out".into())));
    }
    Ok(frame)
}
