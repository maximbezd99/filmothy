use serde::Deserialize;
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, ChildStdout, Command, Stdio},
    thread::JoinHandle,
};

const BUILT_WITH: &str = env!("FILMOTHY_FFMPEG_DIR");

#[derive(Clone, Debug)]
pub struct Ffmpeg {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Probe {
    pub seconds: Option<f64>,
    pub size: Option<(u32, u32)>,
    pub has_audio: bool,
    pub has_video: bool,
    /// The container's own start time: `frame_times` counts from it.
    pub start: f64,
    /// The picture's size as displayed: turned, and its pixels' shape applied.
    pub shown: Option<(u32, u32)>,
    pub alpha: bool,
    /// BT.601's colours, not BT.709's; so is small video that says nothing, as browsers take it.
    pub bt601: bool,
}

impl Ffmpeg {
    /// Beside this program first: the apps for macOS and Windows have their own there.
    pub fn find() -> Result<Ffmpeg, String> {
        let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
        let dirs = beside.into_iter().chain([PathBuf::from(BUILT_WITH)]);
        let exe = |d: &Path, t: &str| d.join(if cfg!(windows) { format!("{t}.exe") } else { t.to_string() });
        let dir = dirs.into_iter().find(|d| exe(d, "ffmpeg").is_file() && exe(d, "ffprobe").is_file())
            .ok_or_else(|| format!("ffmpeg isn't next to the app or in {BUILT_WITH}"))?;
        let (ffmpeg, ffprobe) = (exe(&dir, "ffmpeg"), exe(&dir, "ffprobe"));
        let out = |args: &[&str]| quiet(&ffmpeg).args(args).output()
            .map_err(|e| format!("{} doesn't run: {e}", ffmpeg.display()))
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let version = out(&["-hide_banner", "-version"])?.split_whitespace().nth(2).unwrap_or("?").to_string();
        let encoders = out(&["-hide_banner", "-encoders"])?;
        if !encoders.lines().any(|l| l.split_whitespace().nth(1) == Some("libx264")) {
            return Err(format!("{} has no libx264 to make H.264 video with: use the ffmpeg the build fetches", ffmpeg.display()));
        }
        Ok(Ffmpeg { ffmpeg, ffprobe, version })
    }

    pub fn command(&self) -> Command {
        let mut c = quiet(&self.ffmpeg);
        c.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
        c
    }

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
        let out = quiet(&self.ffprobe)
            .args(["-v", "error", "-print_format", "json", "-show_entries", concat!(
                "stream=codec_type,width,height,color_space,sample_aspect_ratio,pix_fmt:stream_side_data=rotation",
                ":stream_tags=rotate:stream_disposition=attached_pic:format=duration,start_time",
            )])
            .arg(file).output().map_err(|e| format!("ffprobe doesn't run: {e}"))?;
        if !out.status.success() {
            return Err(format!("{} can't be read: {}", file.display(), String::from_utf8_lossy(&out.stderr).trim()));
        }
        let o: Out = serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe said something unexpected: {e}"))?;
        // A song's cover picture is a video stream too.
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

    /// In seconds from `start`, sorted; from the packets, nothing decoded.
    pub fn frame_times(&self, file: &Path, start: f64) -> Result<Vec<f64>, String> {
        let out = quiet(&self.ffprobe)
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time", "-of", "csv=p=0"])
            .arg(file).output().map_err(|e| format!("ffprobe doesn't run: {e}"))?;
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

/// The Windows app has no console, so each ffmpeg it runs would open one on the screen.
fn quiet(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub struct Running {
    child: Child,
    pub out: Option<ChildStdout>,
    /// Read as it comes: a damaged video makes ffmpeg say more than a pipe holds, and it would stop there.
    said: Option<JoinHandle<String>>,
}

impl Running {
    pub fn with_output(c: Command) -> Result<Running, String> {
        Running::start(c, Stdio::piped())
    }

    pub fn without_output(c: Command) -> Result<Running, String> {
        Running::start(c, Stdio::null())
    }

    fn start(mut c: Command, stdout: Stdio) -> Result<Running, String> {
        c.stdout(stdout).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("ffmpeg doesn't run: {e}"))?;
        let out = child.stdout.take();
        let said = child.stderr.take().map(|e| std::thread::spawn(move || last_lines(e)));
        Ok(Running { child, out, said })
    }

    pub fn stdin(&mut self) -> Option<std::process::ChildStdin> {
        self.child.stdin.take()
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.out = None;
        let status = self.child.wait().map_err(|e| e.to_string())?;
        if status.success() {
            return Ok(());
        }
        let said = self.said.take().and_then(|s| s.join().ok()).unwrap_or_default();
        Err(if said.is_empty() { "ffmpeg failed".into() } else { said })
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

fn last_lines(stderr: impl Read) -> String {
    let mut last = VecDeque::new();
    for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
        let line = String::from_utf8_lossy(&line).trim().to_string();
        if !line.is_empty() {
            last.push_back(line);
            if last.len() > 3 {
                last.pop_front();
            }
        }
    }
    Vec::from(last).join(" / ")
}

pub fn read_full(r: &mut impl Read, buf: &mut [u8]) -> bool {
    read_most(r, buf) == buf.len()
}

pub fn read_most(r: &mut impl Read, buf: &mut [u8]) -> usize {
    let mut at = 0;
    while at < buf.len() {
        match r.read(&mut buf[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    at
}
