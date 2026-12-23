//! Whether exports and the preview's stream show what the timeline says, frame for frame, and how fast they're made:
//! `cargo test --release --test timeline -- --nocapture`. Speed is only held to its targets in a release build.

use moodboard::board::{Board, Place, timeline::{Op, Timeline}};
use moodboard::media::{ffmpeg::Ffmpeg, render::{self, Drawing, LiveRequest, Pace, Plan, Progress, Quality, Sources}};
use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}, time::Instant};

const BITS: u32 = 9; // a numbered frame shows its number as bars, one a bit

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

/// num24's numbers start at 256; flash.mp4 flashes and beeps at 1 s and 3 s; beep.wav beeps at 0.5 s.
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
    let disc = "color=c=red@0.6:s=400x400,format=rgba,geq=r=255:g=40:b=40:a='if(lt(hypot(X-200,Y-200),180),200,0)'";
    ffmpeg(ff, &["-f", "lavfi", "-i", disc, "-frames:v", "1", p.to_str().unwrap()]);
    let p = dir.join("music.m4a");
    ffmpeg(ff, &["-f", "lavfi", "-i", "sine=f=330:d=12:sample_rate=48000", "-c:a", "aac", p.to_str().unwrap()]);
}

fn add(b: &mut Board, dir: &Path, name: &str) -> String {
    b.add_media(&fs::read(dir.join(name)).unwrap(), name, Place::default(), None).unwrap().id
}

fn timeline(b: &mut Board, name: &str, (w, h): (u32, u32), ops: Value) -> String {
    let id = b.add_timeline(name, Timeline::new(w, h, 30), Place::default()).unwrap().id;
    let ops: Vec<Op> = serde_json::from_value(ops).unwrap();
    b.try_edit(&id, None, &ops, None).and_then(|e| b.keep_edit(&e)).unwrap();
    id
}

fn frames_of(ff: &Ffmpeg, file: &Path, (w, h): (u32, u32), fmt: &str, ch: usize) -> Vec<Vec<u8>> {
    let out = ff.command().args(["-i", file.to_str().unwrap(), "-f", "rawvideo", "-pix_fmt", fmt, "-"]).output().unwrap();
    assert!(out.status.success());
    out.stdout.chunks_exact(w as usize * h as usize * ch).map(<[u8]>::to_vec).collect()
}

/// Mono, at 48 kHz.
fn sound_of(ff: &Ffmpeg, file: &Path) -> Vec<f32> {
    let out = ff.command().args(["-i", file.to_str().unwrap(), "-ac", "1", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
    out.stdout.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}

fn number(px: &[u8], (w, h): (u32, u32), ch: usize) -> u32 {
    let y = h as usize / 2;
    (0..BITS).map(|k| {
        let x = ((k as f64 + 0.5) * w as f64 / BITS as f64) as usize;
        u32::from(px[(y * w as usize + x) * ch] > 128) << k
    }).sum()
}

/// A player shows the last frame that started by `t`.
fn shown(t: f64, rate: f64) -> u32 {
    (t * rate + 1e-6).floor() as u32
}

/// For the timeline called "cuts".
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

fn onset(s: &[f32], from: f64) -> f64 {
    let i = (from * 48000.0) as usize;
    s[i..].iter().position(|v| v.abs() > 0.3).map_or(f64::INFINITY, |k| (i + k) as f64 / 48000.0)
}

/// -> its bytes, and the seconds till its first fragment had come.
fn gather(make: impl FnOnce(&mut (dyn FnMut(Vec<u8>) -> bool + Send)) -> Result<Vec<String>, String>) -> (Vec<u8>, f64) {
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

fn full<'a>(sources: &'a Sources, plan: &'a Plan, scratch: &'a Path) -> Drawing<'a> {
    Drawing { sources, plan, size: plan.size(0), scratch }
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

    let cuts = timeline(&mut b, "cuts", (640, 360), json!([
        { "op": "add_clip", "item": num30, "start": 0, "from": 1.0, "duration": 2.0 },
        { "op": "add_clip", "item": num24, "start": 2.0, "from": 0.5, "duration": 2.0 },
        { "op": "add_clip", "item": num30, "start": 4.0, "from": 3.3, "duration": 1.0 },
    ]));
    let (plan, _) = b.timeline_plan(&cuts).unwrap();
    let out = scratch.join("cuts.mp4");
    render::export(full(&sources, &plan, &scratch), (0, plan.frames), &out, &Progress::default()).unwrap();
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
    let mut live_wrong = 0;
    for from in [0u32, 70] {
        let (bytes, _) = gather(|take| render::live_video(&sources, &plan, LiveRequest::new(from as u64, Quality::Preview(640)), &scratch, take));
        let file = scratch.join(format!("live{from}.mp4"));
        fs::write(&file, bytes).unwrap();
        let got = frames_of(&ff, &file, (640, 360), "gray", 1);
        live_wrong += (from..150).filter(|&n| got.get((n - from) as usize).is_none_or(|f| number(f, (640, 360), 1) != expected(n))).count();
        live_wrong += got.len().abs_diff(150 - from as usize);
    }
    r.at_most("live stream frames wrong or missing, from the start and from 2.33 s (of 230)", live_wrong as f64, 0.0, true);

    let sync = timeline(&mut b, "sync", (320, 180), json!([
        { "op": "add_clip", "item": flash, "start": 1.0, "from": 0.5, "duration": 3.0 },
        { "op": "add_clip", "item": beep, "start": 4.5, "from": 0.25, "duration": 0.5 },
    ]));
    let (plan, _) = b.timeline_plan(&sync).unwrap();
    let out = scratch.join("sync.mp4");
    render::export(full(&sources, &plan, &scratch), (0, plan.frames), &out, &Progress::default()).unwrap();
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
    let (bytes, _) = gather(|take| render::live_audio(&sources, &plan, LiveRequest::new(30, Quality::Preview(640)), take));
    let file = scratch.join("live.m4a");
    fs::write(&file, bytes).unwrap();
    let live = sound_of(&ff, &file);
    // The stream starts on a whole AAC frame at or before 1 s, with its lead-in before that.
    let starts = (render::sound_start(&plan, 30) as f64 - render::AUDIO_LEAD as f64) / 48000.0;
    let off = [1.5, 3.5, 4.75].iter().map(|&want| (onset(&live, want - 1.25 - starts + 1.0) + starts - want).abs()).fold(0.0, f64::max);
    r.at_most("live stream sound, from 1 s: beeps off their moment, worst (ms)", (off * 1000.0).round(), 10.0, true);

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
    render::export(full(&sources, &plan, &scratch), (0, plan.frames), &out, &Progress::default()).unwrap();
    let speed = 10.0 / t0.elapsed().as_secs_f64();
    r.at_least("1080p export, times real time", (speed * 100.0).round() / 100.0, 3.0, release);
    let t0 = Instant::now();
    let request = || LiveRequest { pace: Pace::FULL, ..LiveRequest::new(120, Quality::Preview(1280)) };
    let (_, first) = gather(|take| render::live_video(&sources, &plan, request(), &scratch, take));
    let speed = (plan.frames - 120) as f64 / 30.0 / t0.elapsed().as_secs_f64();
    r.at_most("live stream of it at 1280 px from 4 s: first frame sent (ms)", (first * 1000.0).round(), 400.0, release);
    r.at_least("live stream of it at 1280 px, as fast as it's taken, times real time", (speed * 100.0).round() / 100.0, 2.0, release);
    let rgb = frames_of(&ff, &out, (1920, 1080), "rgba", 4);
    let worst = [40u64, 75, 200, 230].iter().map(|&n| {
        let (c, _) = render::frame_at(&sources, &plan, n, (1920, 1080), &scratch);
        psnr(&c.px, &rgb[n as usize])
    }).fold(f64::INFINITY, f64::min);
    r.at_least("1080p export vs frame API in colour, worst PSNR (dB)", (worst * 10.0).round() / 10.0, 35.0, true);
    // Each far from the one before, as an agent looks.
    let mut took: Vec<f64> = [7u64, 2, 10, 0, 5, 11, 3, 8, 1, 9, 4, 6].iter().map(|k| {
        let t0 = Instant::now();
        render::frame_at(&sources, &plan, k * 25 + 3, (960, 540), &scratch);
        t0.elapsed().as_secs_f64() * 1000.0
    }).collect();
    took.sort_by(f64::total_cmp);
    r.at_most("frame API at 960 px, here and there, median (ms)", took[6].round(), 150.0, release);
    r.at_most("frame API at 960 px, here and there, slowest of 12 (ms)", took[11].round(), 400.0, release);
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
