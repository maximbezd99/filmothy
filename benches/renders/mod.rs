//! How fast timelines are exported, streamed and shown frame by frame: `cargo bench --bench renders`.

#[path = "../../tests/common/render.rs"]
mod common;

use common::{Dir, Report, SOURCES, add, busy, full, gather, make_sources};
use filmothy::board::Board;
use filmothy::media::{ffmpeg::Ffmpeg, render::{self, LiveRequest, Pace, Progress, Quality, Sources}};
use std::{fs, time::Instant};

fn ms(from: Instant) -> f64 {
    from.elapsed().as_secs_f64() * 1000.0
}

fn main() {
    let ff = Ffmpeg::find().expect("no ffmpeg: build with it (see build.rs)");
    let dir = Dir(std::env::temp_dir().join(format!("filmothy-bench-{}", std::process::id())));
    let (src, board, scratch) = (dir.0.join("src"), dir.0.join("board"), dir.0.join("scratch"));
    for d in [&src, &board, &scratch] {
        fs::create_dir_all(d).unwrap();
    }
    make_sources(&ff, &src);
    let mut b = Board::open(&board).unwrap();
    let ids: Vec<String> = SOURCES.iter().map(|n| add(&mut b, &src, n)).collect();
    let busy = busy(&mut b, &ids);
    let (plan, _) = b.timeline_plan(&busy).unwrap();
    let sources = Sources::new(ff);
    let mut r = Report::default();

    let t0 = Instant::now();
    render::export(full(&sources, &plan, &scratch), (0, plan.frames), &scratch.join("busy.mp4"), &Progress::default()).unwrap();
    r.at_least("1080p export, times real time", 10_000.0 / ms(t0), 3.0);

    let t0 = Instant::now();
    let request = LiveRequest { pace: Pace::FULL, ..LiveRequest::new(120, Quality::Preview(1280)) };
    let (_, first) = gather(|take| render::live_video(&sources, &plan, request, &scratch, take));
    let speed = (plan.frames - 120) as f64 / 30.0 / t0.elapsed().as_secs_f64();
    r.at_most("live stream of it at 1280 px from 4 s: first frame sent (ms)", first * 1000.0, 400.0);
    r.at_least("live stream of it at 1280 px, as fast as it's taken, times real time", speed, 2.0);

    // Each far from the one before, as an agent looks.
    let mut took: Vec<f64> = [7u64, 2, 10, 0, 5, 11, 3, 8, 1, 9, 4, 6].iter().map(|k| {
        let t0 = Instant::now();
        render::frame_at(&sources, &plan, k * 25 + 3, (960, 540), &scratch);
        ms(t0)
    }).collect();
    took.sort_by(f64::total_cmp);
    r.at_most("frame API at 960 px, here and there, median (ms)", took[6], 150.0);
    r.at_most("frame API at 960 px, here and there, slowest of 12 (ms)", took[11], 400.0);
    let t0 = Instant::now();
    for n in (0..60).step_by(5) {
        render::frame_at(&sources, &plan, n, (960, 540), &scratch);
    }
    r.at_most("frame API at 960 px, in order, each (ms)", ms(t0) / 12.0, 60.0);
    r.done();
}
