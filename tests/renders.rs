//! Whether exports and the preview's stream show what the timeline says, frame for frame:
//! `cargo test --test renders -- --nocapture`. How fast they're made is in benches/renders/mod.rs.

#[path = "common/render.rs"]
mod common;

use common::{BITS, Dir, Report, SOURCES, add, busy, full, gather, make_sources, timeline};
use filmothy::board::Board;
use filmothy::media::{ffmpeg::Ffmpeg, render::{self, LiveRequest, Progress, Quality, Sources}};
use serde_json::json;
use std::{fs, path::Path};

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

#[test]
fn renders() {
    let Ok(ff) = Ffmpeg::find() else { panic!("no ffmpeg: build with it (see build.rs)") };
    let dir = Dir(std::env::temp_dir().join(format!("filmothy-eval-{}", std::process::id())));
    let (src, board, scratch) = (dir.0.join("src"), dir.0.join("board"), dir.0.join("scratch"));
    for d in [&src, &board, &scratch] {
        fs::create_dir_all(d).unwrap();
    }
    make_sources(&ff, &src);
    let mut b = Board::open(&board).unwrap();
    let ids: Vec<String> = SOURCES.iter().map(|n| add(&mut b, &src, n)).collect();
    let [num30, num24, flash, beep, ..] = &ids[..] else { unreachable!() };
    let sources = Sources::new(ff.clone());
    let mut r = Report::default();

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
    r.at_most("exported frames showing the wrong source frame (of 150)", wrong as f64, 0.0);
    r.at_most("frames in the export, off from the timeline's", (got.len() as f64 - 150.0).abs(), 0.0);
    let rgb = frames_of(&ff, &out, (640, 360), "rgba", 4);
    let (mut still_wrong, mut worst_psnr) = (0, f64::INFINITY);
    for n in [0u32, 1, 29, 58, 59, 60, 61, 89, 118, 119, 120, 121, 149] {
        let (c, _) = render::frame_at(&sources, &plan, n as u64, (640, 360), &scratch);
        still_wrong += usize::from(number(&c.px, (640, 360), 4) != expected(n));
        worst_psnr = worst_psnr.min(psnr(&c.px, &rgb[n as usize]));
    }
    r.at_most("frame API stills showing the wrong source frame (of 13, at the cuts)", still_wrong as f64, 0.0);
    r.at_least("export vs frame API, worst PSNR (dB)", (worst_psnr * 10.0).round() / 10.0, 35.0);
    let mut live_wrong = 0;
    for from in [0u32, 70] {
        let (bytes, _) = gather(|take| render::live_video(&sources, &plan, LiveRequest::new(from as u64, Quality::Preview(640)), &scratch, take));
        let file = scratch.join(format!("live{from}.mp4"));
        fs::write(&file, bytes).unwrap();
        let got = frames_of(&ff, &file, (640, 360), "gray", 1);
        live_wrong += (from..150).filter(|&n| got.get((n - from) as usize).is_none_or(|f| number(f, (640, 360), 1) != expected(n))).count();
        live_wrong += got.len().abs_diff(150 - from as usize);
    }
    r.at_most("live stream frames wrong or missing, from the start and from 2.33 s (of 230)", live_wrong as f64, 0.0);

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
    r.at_most("flash to beep, worst gap (ms)", (av * 1000.0).round(), 10.0);
    r.at_most("flashes and beeps off their moment, worst (ms)", (placed * 1000.0).round(), 10.0);
    let (bytes, _) = gather(|take| render::live_audio(&sources, &plan, LiveRequest::new(30, Quality::Preview(640)), take));
    let file = scratch.join("live.m4a");
    fs::write(&file, bytes).unwrap();
    let live = sound_of(&ff, &file);
    // The stream starts on a whole AAC frame at or before 1 s, with its lead-in before that.
    let starts = (render::sound_start(&plan, 30) as f64 - render::AUDIO_LEAD as f64) / 48000.0;
    let off = [1.5, 3.5, 4.75].iter().map(|&want| (onset(&live, want - 1.25 - starts + 1.0) + starts - want).abs()).fold(0.0, f64::max);
    r.at_most("live stream sound, from 1 s: beeps off their moment, worst (ms)", (off * 1000.0).round(), 10.0);

    let busy = busy(&mut b, &ids);
    let (plan, _) = b.timeline_plan(&busy).unwrap();
    let out = scratch.join("busy.mp4");
    render::export(full(&sources, &plan, &scratch), (0, plan.frames), &out, &Progress::default()).unwrap();
    let rgb = frames_of(&ff, &out, (1920, 1080), "rgba", 4);
    let worst = [40u64, 75, 200, 230].iter().map(|&n| {
        let (c, _) = render::frame_at(&sources, &plan, n, (1920, 1080), &scratch);
        psnr(&c.px, &rgb[n as usize])
    }).fold(f64::INFINITY, f64::min);
    r.at_least("1080p export vs frame API in colour, worst PSNR (dB)", worst, 35.0);
    r.done();
}
