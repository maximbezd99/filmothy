//! ffmpeg and ffprobe, run as programs of their own (see build/ffmpeg.rs). They
//! only read and write media: everything is handed over raw, through pipes
//! (pixels, samples), and what's done with it is the app's own code.

use serde::Deserialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
};

/// Where ffmpeg was found at build time (build/ffmpeg.rs).
const BUILT_WITH: &str = env!("MOODBOARD_FFMPEG_DIR");

/// The two programs, and what they can do.
#[derive(Clone, Debug)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    /// The H.264 encoder to use, and its quality settings.
    pub h264: Vec<String>,
    pub version: String,
}

/// What's in a media file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    /// Length in seconds, if known.
    pub seconds: Option<f64>,
    /// Width and height of its picture, if it has one.
    pub size: Option<(u32, u32)>,
    pub has_audio: bool,
    pub has_video: bool,
    /// The container's own start time: frames' times are counted from it.
    pub start: f64,
    /// Its picture's size as shown: turned as it says, its pixels' shape applied.
    pub shown: Option<(u32, u32)>,
    /// Its picture can be see-through.
    pub alpha: bool,
    /// Its picture's colours are BT.601's (it says so, or it's small and says
    /// nothing, as browsers take it), not BT.709's.
    pub bt601: bool,
}

impl Ffmpeg {
    /// The programs beside this one (the macOS app has its own), or else the
    /// ones it was built with.
    pub fn find() -> Result<Ffmpeg, String> {
        let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
        let dirs = beside.into_iter().chain([PathBuf::from(BUILT_WITH)]);
        let exe = |d: &Path, t: &str| d.join(if cfg!(windows) { format!("{t}.exe") } else { t.to_string() });
        let dir = dirs.into_iter().find(|d| exe(d, "ffmpeg").is_file() && exe(d, "ffprobe").is_file())
            .ok_or_else(|| format!("ffmpeg isn't next to the app or in {BUILT_WITH}"))?;
        let (ffmpeg, ffprobe) = (exe(&dir, "ffmpeg"), exe(&dir, "ffprobe"));
        let out = |args: &[&str]| Command::new(&ffmpeg).args(args).stdin(Stdio::null()).output()
            .map_err(|e| format!("{} doesn't run: {e}", ffmpeg.display()))
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let version = out(&["-hide_banner", "-version"])?.split_whitespace().nth(2).unwrap_or("?").to_string();
        let encoders = out(&["-hide_banner", "-encoders"])?;
        let has = |name: &str| encoders.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
        let h264: Vec<&str> = if has("h264_videotoolbox") {
            vec!["-c:v", "h264_videotoolbox", "-q:v", "70", "-allow_sw", "1"]
        } else if has("libx264") {
            vec!["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"]
        } else if has("libopenh264") {
            vec!["-c:v", "libopenh264", "-b:v", "8M"]
        } else {
            return Err("this ffmpeg can't make H.264 video".into());
        };
        Ok(Ffmpeg { ffmpeg, ffprobe, h264: h264.into_iter().map(String::from).collect(), version })
    }

    /// ffmpeg, quiet, never reading the terminal.
    pub fn command(&self) -> Command {
        let mut c = Command::new(&self.ffmpeg);
        c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]).stdin(Stdio::null());
        c
    }

    /// What's in a file.
    pub fn probe(&self, file: &Path) -> Result<Probe, String> {
        #[derive(Deserialize)]
        struct Out { #[serde(default)] streams: Vec<Stream>, format: Option<Format> }
        #[derive(Deserialize)]
        struct Stream {
            codec_type: String, width: Option<u32>, height: Option<u32>, color_space: Option<String>,
            sample_aspect_ratio: Option<String>, pix_fmt: Option<String>,
            #[serde(default)] disposition: Disposition, #[serde(default)] side_data_list: Vec<SideData>, #[serde(default)] tags: Tags,
        }
        #[derive(Deserialize, Default)]
        struct SideData { rotation: Option<f64> }
        #[derive(Deserialize, Default)]
        struct Tags { rotate: Option<String> }
        #[derive(Deserialize, Default)]
        struct Disposition { #[serde(default)] attached_pic: u8 }
        #[derive(Deserialize)]
        struct Format { duration: Option<String>, start_time: Option<String> }
        let out = Command::new(&self.ffprobe)
            .args(["-v", "error", "-print_format", "json", "-show_entries", "stream=codec_type,width,height,color_space,sample_aspect_ratio,pix_fmt:stream_side_data=rotation:stream_tags=rotate:stream_disposition=attached_pic:format=duration,start_time"])
            .arg(file).stdin(Stdio::null()).output().map_err(|e| format!("ffprobe doesn't run: {e}"))?;
        if !out.status.success() {
            return Err(format!("{} can't be read: {}", file.display(), String::from_utf8_lossy(&out.stderr).trim()));
        }
        let o: Out = serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe said something unexpected: {e}"))?;
        // (a song's cover picture isn't video)
        let video = o.streams.iter().find(|s| s.codec_type == "video" && s.disposition.attached_pic == 0);
        let num = |v: &Option<String>| v.as_deref().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let format = o.format.as_ref();
        Ok(Probe {
            seconds: format.and_then(|f| num(&f.duration)).filter(|d| *d > 0.0),
            size: video.and_then(|v| Some((v.width?, v.height?))),
            has_video: video.is_some(),
            has_audio: o.streams.iter().any(|s| s.codec_type == "audio"),
            start: format.and_then(|f| num(&f.start_time)).unwrap_or(0.0),
            shown: video.and_then(|v| {
                let (w, h) = (v.width? as f64, v.height? as f64);
                let sar = v.sample_aspect_ratio.as_deref().and_then(|r| r.split_once(':'))
                    .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)).filter(|r| r.is_finite() && *r > 0.0).unwrap_or(1.0);
                let turn = v.side_data_list.iter().find_map(|d| d.rotation).or_else(|| v.tags.rotate.as_deref()?.parse().ok()).unwrap_or(0.0);
                let (w, h) = ((w * sar).round().max(1.0) as u32, h as u32);
                Some(if (turn.abs() as i64) % 180 == 90 { (h, w) } else { (w, h) })
            }),
            alpha: video.and_then(|v| v.pix_fmt.as_deref()).is_some_and(|f| {
                f.starts_with("yuva") || f.starts_with("gbrap") || f.starts_with("ya") || ["rgba", "bgra", "argb", "abgr"].iter().any(|a| f.contains(a))
            }),
            bt601: video.is_some_and(|v| match v.color_space.as_deref() {
                Some("smpte170m" | "bt470bg" | "fcc") => true,
                Some("bt709" | "bt2020nc" | "bt2020c" | "smpte240m") => false,
                _ => v.height.is_some_and(|h| h < 720),
            }),
        })
    }

    /// When each frame of a video is shown, in seconds from its start, in order.
    /// (From its packets: nothing is decoded.)
    pub fn frame_times(&self, file: &Path, start: f64) -> Result<Vec<f64>, String> {
        let out = Command::new(&self.ffprobe)
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0"])
            .arg(file).stdin(Stdio::null()).output().map_err(|e| format!("ffprobe doesn't run: {e}"))?;
        if !out.status.success() {
            return Err(format!("{} can't be read: {}", file.display(), String::from_utf8_lossy(&out.stderr).trim()));
        }
        let mut times: Vec<f64> = String::from_utf8_lossy(&out.stdout).lines()
            .filter_map(|l| l.trim().trim_end_matches(',').parse::<f64>().ok())
            .map(|t| t - start).collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        if times.is_empty() {
            return Err(format!("{} has no frames", file.display()));
        }
        Ok(times)
    }
}

/// A running ffmpeg, stopped if it's dropped before it's done.
pub struct Running {
    child: Child,
    pub out: Option<ChildStdout>,
}

impl Running {
    pub fn start(mut c: Command, piped_out: bool) -> Result<Running, String> {
        c.stdout(if piped_out { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("ffmpeg doesn't run: {e}"))?;
        let out = child.stdout.take();
        Ok(Running { child, out })
    }

    pub fn stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.child.stdin.take()
    }

    /// Wait for it to end. -> what it said went wrong, if it failed.
    pub fn finish(mut self) -> Result<(), String> {
        self.out = None;
        let mut err = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = e.read_to_string(&mut err);
        }
        let status = self.child.wait().map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err(last_lines(&err)) }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// The end of what ffmpeg said (its last lines are the ones that matter).
fn last_lines(err: &str) -> String {
    let lines: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(3)..].join(" / ");
    if tail.is_empty() { "ffmpeg failed".into() } else { tail }
}

/// Read exactly `buf.len()` bytes. -> false at the end of the stream.
pub fn read_full(r: &mut impl Read, buf: &mut [u8]) -> bool {
    let mut at = 0;
    while at < buf.len() {
        match r.read(&mut buf[at..]) {
            Ok(0) => return false,
            Ok(n) => at += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
    true
}
