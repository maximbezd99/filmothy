//! The preview's cost, measured: what playing a timeline in the page costs the server, in
//! CPU and memory, and how soon it shows. `cargo test --release --test preview -- --nocapture`
//! prints every measure next to its target; the test fails on any that's missed (only in a
//! release build, and only on Linux, where /proc says what a process and its ffmpegs use).
//!
//! The timeline is a realistic one: two 1080p videos (with sound) cut together, a picture
//! with see-through parts and a title over them, and a stretch where the second video is
//! on a track above the first. A page is played by a stand-in that takes the stream as a
//! browser does: it starts playing at the first frame, in real time, and stops taking more
//! once it's 20 s ahead.
//!
//!   cpu        CPU seconds (the server and its ffmpegs) for each second played, while
//!              playing in real time from the start (head start included); and for each
//!              second of the timeline streamed as fast as it's taken
//!   peak       the most cores used at once (over half a second) in the first 5 s
//!   first      how soon the first frame is sent
//!   stalls     the stream stays ahead of playback
//!   memory     what the server holds (RSS) idle, streaming, and after 30 streams were
//!              started and dropped (as seeking does); no ffmpeg is left running
//!   frames     the frame API (a stopped playhead): cold, the same frame again, the next one
//!   export     a 1080p export of it, as a multiple of real time
//!
//! "was": the same measure before the stream was paced, frames were put together in
//! YUV and ffmpeg's threads were bounded (on a 16-core EPYC shared with other work).

use moodboard::board::{Board, Place, timeline::{Op, Timeline}};
use moodboard::media::{ffmpeg::Ffmpeg, render::{self, Pace, Plan, Progress, Sources}};
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Clock ticks a second, as /proc counts them (Linux's USER_HZ).
const TICK: f64 = 100.0;

/// A folder of its own, gone afterwards.
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// /proc/<pid>/stat's fields after the name: [state, ppid, ...].
fn stat(pid: &str) -> Option<Vec<u64>> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &s[s.rfind(')')? + 2..];
    Some(rest.split_whitespace().map(|f| f.parse().unwrap_or(0)).collect())
}

/// A field of /proc/<pid>/status, in kB.
fn status_kb(pid: &str, key: &str) -> u64 {
    let s = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    s.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0)
}

/// This process's children: their ids (as each of its threads started them).
fn children() -> Vec<String> {
    fs::read_dir("/proc/self/task").into_iter().flatten().flatten()
        .filter_map(|t| fs::read_to_string(t.path().join("children")).ok())
        .flat_map(|c| c.split_whitespace().map(String::from).collect::<Vec<_>>())
        .collect()
}

/// CPU seconds this thread has used.
fn mine() -> f64 {
    stat("thread-self").map_or(0.0, |f| (f[11] + f[12]) as f64 / TICK)
}

/// CPU seconds used so far by this process and its ffmpegs (running, and ended).
fn cpu() -> f64 {
    let kids: u64 = children().iter().filter_map(|p| stat(p)).map(|f| f[11] + f[12]).sum();
    let me = stat("self").unwrap();
    (me[11] + me[12] + me[13] + me[14] + kids) as f64 / TICK
}

/// A field of /proc/<pid>/smaps_rollup, in kB.
fn rollup_kb(pid: &str, key: &str) -> u64 {
    let s = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap_or_default();
    s.lines().find(|l| l.starts_with(key)).and_then(|l| l.split_whitespace().nth(1)?.parse().ok()).unwrap_or(0)
}

/// MB held: by this process (RSS), and by its ffmpegs (PSS: the libraries they share are counted once).
fn rss() -> (f64, f64) {
    let kids: u64 = children().iter().map(|p| rollup_kb(p, "Pss:")).sum();
    (status_kb("self", "VmRSS:") as f64 / 1024.0, kids as f64 / 1024.0)
}

/// Samples of (seconds since `t0`, CPU seconds, MB held by this process, MB by its ffmpegs), every 50 ms till `stop`.
/// (What sampling itself takes is left out.)
fn sample(t0: Instant, stop: &AtomicBool) -> Vec<(f64, f64, f64, f64)> {
    let mut out = vec![];
    while !stop.load(Ordering::Relaxed) {
        let (me, kids) = rss();
        out.push((t0.elapsed().as_secs_f64(), cpu() - mine(), me, kids));
        std::thread::sleep(Duration::from_millis(50));
    }
    out
}

/// The most cores used at once over `window` seconds, within the first `within` seconds.
fn peak(samples: &[(f64, f64, f64, f64)], window: f64, within: f64) -> f64 {
    let mut best: f64 = 0.0;
    for (i, a) in samples.iter().enumerate().filter(|(_, a)| a.0 < within) {
        if let Some(b) = samples[i..].iter().find(|b| b.0 >= a.0 + window) {
            best = best.max((b.1 - a.1) / (b.0 - a.0));
        }
    }
    best
}

fn ffmpeg(ff: &Ffmpeg, args: &[&str]) {
    let out = ff.command().args(args).output().unwrap();
    assert!(out.status.success(), "ffmpeg {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// Two 1080p videos with sound (30 s and 24 s), a see-through picture. Kept between runs.
fn sources(ff: &Ffmpeg) -> PathBuf {
    let dir = std::env::temp_dir().join("moodboard-preview-sources-1");
    if dir.join("done").exists() {
        return dir;
    }
    fs::create_dir_all(&dir).unwrap();
    let x264 = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-g", "60", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"];
    for (name, secs, look, tone) in [("a.mp4", 30, "null", 440), ("b.mp4", 24, "hue=h=120", 660)] {
        let v = format!("testsrc2=s=1920x1080:r=30:d={secs}");
        let a = format!("sine=f={tone}:d={secs}:sample_rate=48000");
        let p = dir.join(name);
        ffmpeg(ff, &[&["-y", "-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", &a, "-vf", look][..], &x264, &[p.to_str().unwrap()]].concat());
    }
    let p = dir.join("logo.png");
    ffmpeg(ff, &["-y", "-f", "lavfi", "-i", "color=c=red:s=600x600,format=rgba,geq=r=255:g=40:b=40:a='if(lt(hypot(X-300,Y-300),280),200,0)'", "-frames:v", "1", p.to_str().unwrap()]);
    fs::write(dir.join("done"), "").unwrap();
    dir
}

/// The timeline (30 s, 1080p at 30 fps): its plan.
fn plan(src: &Path, board: &Path) -> Plan {
    let mut b = Board::open(board).unwrap();
    let mut add = |n: &str| b.add_media(&fs::read(src.join(n)).unwrap(), n, Place::default(), None).unwrap().id;
    let (a, v, logo) = (add("a.mp4"), add("b.mp4"), add("logo.png"));
    let title = b.add_text("The preview, measured", Place::default()).unwrap().id;
    let id = b.add_timeline("preview", Timeline::new(1920, 1080, 30), Place::default()).unwrap().id;
    let ops: Vec<Op> = serde_json::from_value(json!([
        { "op": "add_track", "kind": "video", "name": "Over" },
        { "op": "add_clip", "item": a, "track": "V1", "start": 0, "from": 2.0, "duration": 8.0 },
        { "op": "add_clip", "item": v, "track": "V1", "start": 8.0, "from": 4.0, "duration": 7.0 },
        { "op": "add_clip", "item": a, "track": "V1", "start": 15.0, "from": 12.0, "duration": 9.0 },
        { "op": "add_clip", "item": v, "track": "V1", "start": 24.0, "from": 10.0, "duration": 6.0 },
        { "op": "add_clip", "item": logo, "track": "Over", "start": 3.0, "duration": 3.0 },
        { "op": "add_clip", "item": title, "track": "Over", "start": 10.0, "duration": 3.0 },
        { "op": "add_clip", "item": v, "track": "Over", "start": 18.0, "from": 1.0, "duration": 3.0 },
    ])).unwrap();
    b.edit_timeline(&id, &ops, None).unwrap();
    b.timeline_plan(&id).unwrap().0
}

/// A page playing the stream: from its first frame, in real time, for `play` seconds (then it
/// lets go); taking pieces while it has less than 20 s ahead.
struct Page {
    t0: Instant,
    play: f64,
    /// Seconds it keeps ahead at most.
    ahead: f64,
    fps: f64,
    started: Option<Instant>,
    frames: u64,
    /// Where playback is (s), when it was last moved on, and the time spent waiting for frames.
    at: f64,
    last: Option<Instant>,
    stalled: f64,
}

impl Page {
    fn take(&mut self, piece: &[u8]) -> bool {
        let now = Instant::now();
        let had = self.frames as f64 / self.fps;
        if let Some(last) = self.last {
            let dt = (now - last).as_secs_f64();
            // (a stall: it caught up with what it had, past the first second)
            if self.at + dt > had && had > 1.0 { self.stalled += self.at + dt - had }
            self.at = (self.at + dt).min(had);
        }
        self.frames += piece.windows(4).filter(|w| w == b"moof").count() as u64;
        if self.started.is_none() && self.frames > 0 {
            self.started = Some(now);
        }
        self.last = self.started.map(|_| now);
        loop {
            let played = self.started.map_or(0.0, |s| s.elapsed().as_secs_f64());
            if played >= self.play || self.t0.elapsed().as_secs_f64() > self.play + 30.0 {
                return false;
            }
            let ahead = self.frames as f64 / self.fps - (self.at + self.last.map_or(0.0, |l| l.elapsed().as_secs_f64()));
            if ahead < self.ahead {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// What a stream cost.
#[derive(Debug)]
struct Streamed {
    first: f64,
    cpu: f64,
    wall: f64,
    seconds: f64,
    peak: f64,
    first5: f64,
    stalled: f64,
    rss: (f64, f64),
}

/// Stream `plan` from frame `from`, `w` wide, to a page playing it for `play` seconds
/// (`ahead`: the most it keeps ahead).
fn stream(sources: &Sources, plan: &Plan, (from, w, pace): (u64, u32, Pace), (play, ahead): (f64, f64), scratch: &Path) -> Streamed {
    let c0 = cpu();
    let t0 = Instant::now();
    let stop = AtomicBool::new(false);
    let mut page = Page { t0, play, ahead, fps: plan.fps as f64, started: None, frames: 0, at: 0.0, last: None, stalled: 0.0 };
    let samples = std::thread::scope(|s| {
        let sampler = s.spawn(|| { let got = sample(t0, &stop); (got, mine()) });
        let mut take = |p: Vec<u8>| page.take(&p);
        render::live_video_paced(sources, plan, (from, render::Quality::Preview(w)), pace, scratch, &mut take).unwrap();
        stop.store(true, Ordering::Relaxed);
        sampler.join().unwrap()
    });
    let (samples, sampling) = samples;
    let wall = t0.elapsed().as_secs_f64();
    let first = page.started.map_or(f64::INFINITY, |s| (s - t0).as_secs_f64());
    let cpu = cpu() - c0 - sampling;
    let samples: Vec<_> = samples.into_iter().map(|(t, c, m, k)| (t, c - c0, m, k)).collect();
    let first5 = samples.iter().rfind(|s| s.0 <= 5.0).map_or(0.0, |s| s.1 / s.0.max(0.05));
    let rss = samples.iter().fold((0f64, 0f64), |m, s| (m.0.max(s.2), m.1.max(s.3)));
    Streamed { first, cpu, wall, seconds: page.frames as f64 / page.fps, peak: peak(&samples, 0.5, 5.0), first5, stalled: page.stalled, rss }
}

struct Report(Vec<(String, f64, String, bool)>);
impl Report {
    fn at_most(&mut self, what: &str, v: f64, target: f64, held: bool) {
        self.0.push((what.into(), (v * 1000.0).round() / 1000.0, format!("<= {target}"), !held || v <= target));
    }
    fn at_least(&mut self, what: &str, v: f64, target: f64, held: bool) {
        self.0.push((what.into(), (v * 1000.0).round() / 1000.0, format!(">= {target}"), !held || v >= target));
    }
}

#[test]
fn preview() {
    if !Path::new("/proc/self/stat").exists() {
        return;
    }
    let ff = Ffmpeg::find().expect("no ffmpeg: build with it (see build/ffmpeg.rs)");
    let src = sources(&ff);
    let dir = Dir(std::env::temp_dir().join(format!("moodboard-preview-{}", std::process::id())));
    let (board, scratch) = (dir.0.join("board"), dir.0.join("scratch"));
    for d in [&board, &scratch] {
        fs::create_dir_all(d).unwrap();
    }
    let plan = plan(&src, &board);
    let sources = Sources::new(ff.clone());
    let mut r = Report(vec![]);
    let held = !cfg!(debug_assertions);
    let idle = rss();
    // (what's in the files is known: it's looked at once, when they're added)
    for l in &plan.layers {
        if let render::Visual::Video { file, .. } = &l.visual {
            sources.info(file).unwrap();
        }
    }

    // (played in real time from the start, for 12 s: the head start and what follows)
    let p = stream(&sources, &plan, (0, 1280, Pace::PLAY), (12.0, 20.0), &scratch);
    r.at_most("1280 px, played 12 s: CPU s per second played (was 2.8 to 4.1)", p.cpu / 12.0, 1.3, held);
    r.at_most("1280 px, played 12 s: most cores at once in the first 5 s, over 0.5 s (was 7.6 to 10)", p.peak, 3.5, held);
    r.at_most("1280 px, played 12 s: cores on average in the first 5 s (was 4.9 to 7)", p.first5, 2.0, held);
    r.at_most("1280 px, played 12 s: first frame sent (ms)", p.first * 1000.0, 400.0, held);
    r.at_most("1280 px, played 12 s: stalled (ms)", p.stalled * 1000.0, 0.0, held);
    r.at_most("1280 px, streaming: MB held, the server (was 136 to 150)", p.rss.0, 80.0, held);
    r.at_most("1280 px, streaming: MB held, its ffmpegs (was 398 to 423)", p.rss.1, 300.0, held);
    for (w, was, most) in [(1280, "1.15 to 1.22", 0.8), (640, "0.69 to 0.74", 0.55)] {
        // (all of it, as fast as it's taken: what each second of it costs)
        let p = stream(&sources, &plan, (0, w, Pace::FULL), (1000.0, f64::INFINITY), &scratch);
            r.at_most(&format!("{w} px, all 30 s: CPU s per second of the timeline (was {was})"), p.cpu / p.seconds, most, held);
        r.at_least(&format!("{w} px, all 30 s, as fast as it's taken: times real time"), p.seconds / p.wall, 3.0, held);
    }

    // (30 streams started and dropped, from here and there, as seeking does)
    for k in 0..30u64 {
        stream(&sources, &plan, ((k * 37 % 28) * 30, 1280, Pace::PLAY), (0.4, 20.0), &scratch);
    }
    std::thread::sleep(Duration::from_millis(300));
    let after = rss();
    r.at_most("MB held idle, the server", idle.0, 60.0, held);
    r.at_most("MB held after 30 streams, the server, more than idle (was 510 to 577)", after.0 - idle.0, 100.0, held);
    r.at_most("ffmpegs left running after 30 streams", children().len() as f64, 0.0, true);

    // (the frame API: a stopped playhead, 960 px)
    let fresh = Sources::new(ff.clone());
    let one = |n: u64| {
        let c0 = cpu();
        let t0 = Instant::now();
        render::frame_jpeg(&fresh, &plan, n, plan.out_size(960), &scratch, 88).unwrap();
        (t0.elapsed().as_secs_f64() * 1000.0, cpu() - c0)
    };
    let cold = one(400);
    let warm = one(400);
    let next = one(401);
    let far = one(700);
    r.at_most("frame API: cold (ms)", cold.0, 600.0, held);
    r.at_most("frame API: cold, CPU s", cold.1, 1.0, held);
    r.at_most("frame API: the same frame again (ms) (was 14 to 16)", warm.0, 5.0, held);
    r.at_most("frame API: the next frame (ms)", next.0, 40.0, held);
    r.at_most("frame API: far from the last (ms)", far.0, 500.0, held);
    let kept = rss();
    r.at_most("MB held by ffmpegs kept after looking at frames", kept.1, 250.0, held);
    std::thread::sleep(Duration::from_secs(20));
    r.at_most("ffmpegs kept 20 s after looking at frames", children().len() as f64, 0.0, true);
    drop(fresh);

    // (an export of it, at 1080p)
    let c0 = cpu();
    let t0 = Instant::now();
    render::export(&sources, &plan, (0, plan.frames), 0, &scratch.join("out.mp4"), &scratch, &Progress::default()).unwrap();
    let (wall, used) = (t0.elapsed().as_secs_f64(), cpu() - c0);
    r.at_least("1080p export: times real time (was 4.7 to 4.9)", 30.0 / wall, 3.0, held);
    r.at_most("1080p export: CPU s per second of the timeline (was 2.1)", used / 30.0, 1.8, held);

    let missed: Vec<&str> = r.0.iter().filter(|m| !m.3).map(|m| m.0.as_str()).collect();
    for (what, v, target, ok) in &r.0 {
        println!("{v:>9}  {target:<9} {} {what}", if *ok { " " } else { "x" });
    }
    assert!(missed.is_empty(), "targets missed: {missed:?}");
}
