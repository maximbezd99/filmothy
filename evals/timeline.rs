//! Timelines' renders, measured: whether what's exported is what the timeline
//! says, frame for frame and sample for sample, and how quickly it's made.
//! `cargo test --release --test timeline -- --nocapture` prints every measure
//! next to its target; the test fails on any that's missed. (Speed is only held to
//! its targets in a release build: a debug build is many times slower.)
//!
//! The sources are made here, by ffmpeg, so that what's in them can be read back
//! from the result: each frame of a numbered video shows its number as bars (one
//! a bit), a flash video flashes and beeps at known moments. A timeline of cuts
//! between them (at another frame rate too), is exported, decoded, and read:
//!
//!   cut accuracy     every exported frame shows the source frame it should: the
//!                    last one that started at or before that moment (as players
//!                    show it), across cuts, in-points and frame rates
//!   still accuracy   so do the frames the frame API gives (what agents look at)
//!   sync             a flash and its beep come out together, where they should
//!   fidelity         an exported frame looks like the frame API's (PSNR)
//!   length           the export has as many frames as the timeline
//!   speed            a 1080p timeline of video, picture, title and music, as a
//!                    multiple of real time; and how long the frame API takes
//!   live             the preview's stream (made as it's played): the same frames,
//!                    from the start or the middle, its sound in place, its first
//!                    piece soon, and made faster than it plays

use moodboard::board::{Board, Place, timeline::{Op, Timeline}};
use moodboard::media::{ffmpeg::Ffmpeg, render::{self, Progress, Sources}};
use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}, time::Instant};

const BITS: u32 = 9; // bars a numbered frame shows its number with

/// A folder of its own, gone afterwards.
struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ffmpeg(ff: &Ffmpeg, args: &[&str]) {
    let out = ff.command().args(args).output().unwrap();
    assert!(out.status.success(), "ffmpeg {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// The sources: numbered videos at 30 and 24 fps (the latter's numbers start at
/// 256), a flash video (white frames with beeps at 1 s and 3 s), a beep (wav, at
/// 0.5 s), a big video, a picture with see-through parts, and music.
fn make_sources(ff: &Ffmpeg, dir: &Path) {
    let bars = |plus: u32| format!("format=gray,geq=lum='255*mod(floor((N+{plus})/pow(2,floor(X*{BITS}/W))),2)',format=yuv420p");
    let x264 = ["-c:v", "libx264", "-preset", "veryfast", "-crf", "12", "-g", "24", "-bf", "2"];
    for (name, rate, plus) in [("num30.mp4", 30, 0), ("num24.mp4", 24, 256)] {
        let src = format!("color=c=black:s=320x180:r={rate}:d=8");
        let p = dir.join(name);
        ffmpeg(ff, &[&["-f", "lavfi", "-i", &src, "-vf", &bars(plus)][..], &x264, &[p.to_str().unwrap()]].concat());
    }
    let p = dir.join("flash.mp4");
    let beeps = "aevalsrc=0.8*sin(2*PI*1000*t)*(between(t\\,1\\,1+1/30)+between(t\\,3\\,3+1/30)):s=48000:d=4";
    ffmpeg(ff, &[&["-f", "lavfi", "-i", "color=c=black:s=320x180:r=30:d=4", "-f", "lavfi", "-i", beeps,
        "-vf", "format=gray,geq=lum='255*(eq(N\\,30)+eq(N\\,90))',format=yuv420p"][..], &x264, &["-c:a", "aac", "-shortest", p.to_str().unwrap()]].concat());
    let p = dir.join("beep.wav");
    ffmpeg(ff, &["-f", "lavfi", "-i", "aevalsrc=0.8*sin(2*PI*1000*t)*between(t\\,0.5\\,0.52):s=48000:d=1", p.to_str().unwrap()]);
    let p = dir.join("big.mp4");
    ffmpeg(ff, &[&["-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=12", "-pix_fmt", "yuv420p"][..], &x264, &[p.to_str().unwrap()]].concat());
    let p = dir.join("logo.png");
    ffmpeg(ff, &["-f", "lavfi", "-i", "color=c=red@0.6:s=400x400,format=rgba,geq=r=255:g=40:b=40:a='if(lt(hypot(X-200,Y-200),180),200,0)'", "-frames:v", "1", p.to_str().unwrap()]);
    let p = dir.join("music.m4a");
    ffmpeg(ff, &["-f", "lavfi", "-i", "sine=f=330:d=12:sample_rate=48000", "-c:a", "aac", p.to_str().unwrap()]);
}

fn add(b: &mut Board, dir: &Path, name: &str) -> String {
    b.add_media(&fs::read(dir.join(name)).unwrap(), name, Place::default(), None).unwrap().id
}

fn timeline(b: &mut Board, name: &str, (w, h): (u32, u32), ops: Value) -> String {
    let id = b.add_timeline(name, Timeline::new(w, h, 30), Place::default()).unwrap().id;
    let ops: Vec<Op> = serde_json::from_value(ops).unwrap();
    b.edit_timeline(&id, &ops, None).unwrap();
    id
}

/// An mp4's frames, decoded: (frames of w×h×channels bytes).
fn frames_of(ff: &Ffmpeg, file: &Path, (w, h): (u32, u32), fmt: &str, ch: usize) -> Vec<Vec<u8>> {
    let out = ff.command().args(["-i", file.to_str().unwrap(), "-f", "rawvideo", "-pix_fmt", fmt, "-"]).output().unwrap();
    assert!(out.status.success());
    out.stdout.chunks_exact(w as usize * h as usize * ch).map(<[u8]>::to_vec).collect()
}

/// An mp4's sound, mono at 48 kHz.
fn sound_of(ff: &Ffmpeg, file: &Path) -> Vec<f32> {
    let out = ff.command().args(["-i", file.to_str().unwrap(), "-ac", "1", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
    out.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

/// The number a numbered frame shows (gray, w×h).
fn number(px: &[u8], (w, h): (u32, u32), ch: usize) -> u32 {
    let y = h as usize / 2;
    (0..BITS).map(|k| {
        let x = ((k as f64 + 0.5) * w as f64 / BITS as f64) as usize;
        u32::from(px[(y * w as usize + x) * ch] > 128) << k
    }).sum()
}

/// The source frame a player shows at `t` seconds into a source at `rate` fps.
fn shown(t: f64, rate: f64) -> u32 {
    (t * rate + 1e-6).floor() as u32
}

/// What the cuts timeline should show at each of its 150 frames.
fn expected(n: u32) -> u32 {
    let t = n as f64 / 30.0;
    match n {
        0..60 => shown(1.0 + t, 30.0),
        60..120 => 256 + shown(0.5 + (t - 2.0), 24.0),
        _ => shown(3.3 + (t - 4.0), 30.0),
    }
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let se: f64 = a.iter().zip(b).map(|(x, y)| (*x as f64 - *y as f64).powi(2)).sum();
    let mse = se / a.len() as f64;
    if mse == 0.0 { 99.0 } else { 10.0 * (255.0f64 * 255.0 / mse).log10() }
}

/// The first moment after `from` seconds that the sound is loud.
fn onset(s: &[f32], from: f64) -> f64 {
    let i = (from * 48000.0) as usize;
    s[i..].iter().position(|v| v.abs() > 0.3).map_or(f64::INFINITY, |k| (i + k) as f64 / 48000.0)
}

/// A live stream (render::live_video or live_audio), gathered: its bytes, and how long it took
/// till its first fragment (the first that can be played, past the header) had come (s).
fn gather(make: impl FnOnce(&mut (dyn FnMut(Vec<u8>) -> bool + Send)) -> Result<(), String>) -> (Vec<u8>, f64) {
    let t0 = Instant::now();
    let (mut all, mut first) = (vec![], None);
    let mut take = |p: Vec<u8>| {
        all.extend(p);
        if first.is_none() && all.windows(4).any(|w| w == b"mdat") {
            first = Some(t0.elapsed().as_secs_f64());
        }
        true
    };
    make(&mut take).unwrap();
    (all, first.unwrap_or(f64::INFINITY))
}

struct Report(Vec<(String, f64, String, bool)>);
impl Report {
    fn at_most(&mut self, what: &str, v: f64, target: f64, held: bool) {
        self.0.push((what.into(), v, format!("<= {target}"), !held || v <= target));
    }
    fn at_least(&mut self, what: &str, v: f64, target: f64, held: bool) {
        self.0.push((what.into(), v, format!(">= {target}"), !held || v >= target));
    }
}

#[test]
fn renders() {
    let Ok(ff) = Ffmpeg::find() else { panic!("no ffmpeg: build with it (see build/ffmpeg.rs)") };
    let dir = Dir(std::env::temp_dir().join(format!("moodboard-eval-{}", std::process::id())));
    let (src, board, scratch) = (dir.0.join("src"), dir.0.join("board"), dir.0.join("scratch"));
    for d in [&src, &board, &scratch] {
        fs::create_dir_all(d).unwrap();
    }
    make_sources(&ff, &src);
    let mut b = Board::open(&board).unwrap();
    let ids: Vec<String> = ["num30.mp4", "num24.mp4", "flash.mp4", "beep.wav", "big.mp4", "logo.png", "music.m4a"]
        .iter().map(|n| add(&mut b, &src, n)).collect();
    let [num30, num24, flash, beep, big, logo, music] = &ids[..] else { unreachable!() };
    let title = b.add_text("Eval: a title over it", Place::default()).unwrap().id;
    let sources = Sources::new(ff.clone());
    let mut r = Report(vec![]);
    let release = !cfg!(debug_assertions);

    // cuts, in-points and frame rates
    let cuts = timeline(&mut b, "cuts", (640, 360), json!([
        { "op": "add_clip", "item": num30, "start": 0, "from": 1.0, "duration": 2.0 },
        { "op": "add_clip", "item": num24, "start": 2.0, "from": 0.5, "duration": 2.0 },
        { "op": "add_clip", "item": num30, "start": 4.0, "from": 3.3, "duration": 1.0 },
    ]));
    let (plan, _) = b.timeline_plan(&cuts).unwrap();
    let out = scratch.join("cuts.mp4");
    render::export(&sources, &plan, (0, plan.frames), 0, &out, &scratch, &Progress::default()).unwrap();
    let got = frames_of(&ff, &out, (640, 360), "gray", 1);
    let wrong = (0..150u32).filter(|&n| got.get(n as usize).is_none_or(|f| number(f, (640, 360), 1) != expected(n))).count();
    r.at_most("exported frames showing the wrong source frame (of 150)", wrong as f64, 0.0, true);
    r.at_most("frames in the export, off from the timeline's", (got.len() as f64 - 150.0).abs(), 0.0, true);
    let rgb = frames_of(&ff, &out, (640, 360), "rgba", 4);
    let (mut still_wrong, mut worst_psnr) = (0, f64::INFINITY);
    for n in [0u32, 1, 29, 58, 59, 60, 61, 89, 118, 119, 120, 121, 149] {
        let (c, _) = render::frame_at(&sources, &plan, n as u64, (640, 360), &scratch);
        still_wrong += usize::from(number(&c.px, (640, 360), 4) != expected(n));
        worst_psnr = worst_psnr.min(psnr(&c.px, &rgb[n as usize]));
    }
    r.at_most("frame API stills showing the wrong source frame (of 13, at the cuts)", still_wrong as f64, 0.0, true);
    r.at_least("export vs frame API, worst PSNR (dB)", (worst_psnr * 10.0).round() / 10.0, 35.0, true);
    // (the preview's stream: from the start, and from the middle)
    let mut live_wrong = 0;
    for from in [0u32, 70] {
        let (bytes, _) = gather(|take| render::live_video(&sources, &plan, (from as u64, render::Quality::Preview(640)), &scratch, take));
        let file = scratch.join(format!("live{from}.mp4"));
        fs::write(&file, bytes).unwrap();
        let got = frames_of(&ff, &file, (640, 360), "gray", 1);
        live_wrong += (from..150).filter(|&n| got.get((n - from) as usize).is_none_or(|f| number(f, (640, 360), 1) != expected(n))).count();
        live_wrong += got.len().abs_diff(150 - from as usize);
    }
    r.at_most("live stream frames wrong or missing, from the start and from 2.33 s (of 230)", live_wrong as f64, 0.0, true);

    // a flash and its beep; a beep from a sound
    let sync = timeline(&mut b, "sync", (320, 180), json!([
        { "op": "add_clip", "item": flash, "start": 1.0, "from": 0.5, "duration": 3.0 },
        { "op": "add_clip", "item": beep, "start": 4.5, "from": 0.25, "duration": 0.5 },
    ]));
    let (plan, _) = b.timeline_plan(&sync).unwrap();
    let out = scratch.join("sync.mp4");
    render::export(&sources, &plan, (0, plan.frames), 0, &out, &scratch, &Progress::default()).unwrap();
    let frames = frames_of(&ff, &out, (320, 180), "gray", 1);
    let bright: Vec<f64> = frames.iter().enumerate().filter(|(_, f)| f[f.len() / 2] > 128).map(|(n, _)| n as f64 / 30.0).collect();
    let sound = sound_of(&ff, &out);
    let mut av: f64 = 0.0;
    let mut placed: f64 = 0.0;
    for want in [1.5, 3.5] {
        let v = bright.iter().copied().find(|t| (t - want).abs() < 0.5).unwrap_or(f64::INFINITY);
        let a = onset(&sound, want - 0.3);
        av = av.max((a - v).abs());
        placed = placed.max((v - want).abs()).max((a - want).abs());
    }
    placed = placed.max((onset(&sound, 4.5) - 4.75).abs());
    r.at_most("flash to beep, worst gap (ms)", (av * 1000.0).round(), 10.0, true);
    r.at_most("flashes and beeps off their moment, worst (ms)", (placed * 1000.0).round(), 10.0, true);
    // (the preview's sound, from 1 s: its beeps where they are in the export)
    let (bytes, _) = gather(|take| render::live_audio(&sources, &plan, (30, render::Quality::Preview(640)), take));
    let file = scratch.join("live.m4a");
    fs::write(&file, bytes).unwrap();
    let live = sound_of(&ff, &file);
    // (it starts on the grid of AAC frames at or before 1 s, its lead-in before that: as the server says)
    let starts = (render::sound_start(&plan, 30) as f64 - render::AUDIO_LEAD as f64) / 48000.0;
    let off = [1.5, 3.5, 4.75].iter().map(|&want| (onset(&live, want - 1.25 - starts + 1.0) + starts - want).abs()).fold(0.0, f64::max);
    r.at_most("live stream sound, from 1 s: beeps off their moment, worst (ms)", (off * 1000.0).round(), 10.0, true);

    // speed: 1080p, two cuts of video, a picture and a title over them, music
    let busy = timeline(&mut b, "busy", (1920, 1080), json!([
        { "op": "add_track", "kind": "video", "name": "Over" },
        { "op": "add_clip", "item": big, "track": "V1", "start": 0, "duration": 5.0 },
        { "op": "add_clip", "item": big, "track": "V1", "start": 5.0, "from": 3.0, "duration": 5.0 },
        { "op": "add_clip", "item": logo, "track": "Over", "start": 1.0, "duration": 4.0 },
        { "op": "add_clip", "item": title, "track": "Over", "start": 6.0, "duration": 3.0 },
        { "op": "add_clip", "item": music, "track": "A1", "start": 0, "duration": 10.0 },
    ]));
    let (plan, _) = b.timeline_plan(&busy).unwrap();
    let out = scratch.join("busy.mp4");
    let t0 = Instant::now();
    render::export(&sources, &plan, (0, plan.frames), 0, &out, &scratch, &Progress::default()).unwrap();
    let speed = 10.0 / t0.elapsed().as_secs_f64();
    r.at_least("1080p export, times real time", (speed * 100.0).round() / 100.0, 3.0, release);
    let t0 = Instant::now();
    let (_, first) = gather(|take| render::live_video_paced(&sources, &plan, (120, render::Quality::Preview(1280)), render::Pace::FULL, &scratch, take));
    let speed = (plan.frames - 120) as f64 / 30.0 / t0.elapsed().as_secs_f64();
    r.at_most("live stream of it at 1280 px from 4 s: first frame sent (ms)", (first * 1000.0).round(), 400.0, release);
    r.at_least("live stream of it at 1280 px, as fast as it's taken, times real time", (speed * 100.0).round() / 100.0, 2.0, release);
    // (colour: what's exported looks like what the frame API shows, title and see-through picture too)
    let rgb = frames_of(&ff, &out, (1920, 1080), "rgba", 4);
    let worst = [40u64, 75, 200, 230].iter().map(|&n| {
        let (c, _) = render::frame_at(&sources, &plan, n, (1920, 1080), &scratch);
        psnr(&c.px, &rgb[n as usize])
    }).fold(f64::INFINITY, f64::min);
    r.at_least("1080p export vs frame API in colour, worst PSNR (dB)", (worst * 10.0).round() / 10.0, 35.0, true);
    // (frames here and there, as an agent looks: each one far from the one before)
    let mut took: Vec<f64> = [7u64, 2, 10, 0, 5, 11, 3, 8, 1, 9, 4, 6].iter().map(|k| {
        let t0 = Instant::now();
        render::frame_at(&sources, &plan, k * 25 + 3, (960, 540), &scratch);
        t0.elapsed().as_secs_f64() * 1000.0
    }).collect();
    took.sort_by(f64::total_cmp);
    r.at_most("frame API at 960 px, here and there, median (ms)", took[6].round(), 150.0, release);
    r.at_most("frame API at 960 px, here and there, slowest of 12 (ms)", took[11].round(), 400.0, release);
    // (and one after another, as a contact sheet or scrubbing does)
    let t0 = Instant::now();
    for n in (0..60).step_by(5) {
        render::frame_at(&sources, &plan, n, (960, 540), &scratch);
    }
    r.at_most("frame API at 960 px, in order, each (ms)", (t0.elapsed().as_secs_f64() * 1000.0 / 12.0).round(), 60.0, release);

    let missed: Vec<&str> = r.0.iter().filter(|m| !m.3).map(|m| m.0.as_str()).collect();
    for (what, v, target, ok) in &r.0 {
        println!("{v:>8}  {target:<8} {} {what}", if *ok { " " } else { "x" });
    }
    assert!(missed.is_empty(), "targets missed: {missed:?}");
}
