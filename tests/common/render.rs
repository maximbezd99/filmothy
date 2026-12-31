//! What tests/renders.rs and the benches on rendering (benches/) share.
#![allow(dead_code)]

use filmothy::board::{Board, Place, timeline::{Op, Timeline}};
use filmothy::media::{ffmpeg::Ffmpeg, render::{Drawing, Plan, Sources}};
use serde_json::{Value, json};
use std::{fs, path::{Path, PathBuf}, time::Instant};

pub const BITS: u32 = 9; // a numbered frame shows its number as bars, one a bit

/// What `make_sources` makes.
pub const SOURCES: [&str; 7] = ["num30.mp4", "num24.mp4", "flash.mp4", "beep.wav", "big.mp4", "logo.png", "music.m4a"];

pub struct Dir(pub PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn ffmpeg(ff: &Ffmpeg, args: &[&str]) {
    let out = ff.command().args(args).output().unwrap();
    assert!(out.status.success(), "ffmpeg {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// num24's numbers start at 256; flash.mp4 flashes and beeps at 1 s and 3 s; beep.wav beeps at 0.5 s.
pub fn make_sources(ff: &Ffmpeg, dir: &Path) {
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

pub fn add(b: &mut Board, dir: &Path, name: &str) -> String {
    b.add_media(&fs::read(dir.join(name)).unwrap(), name, Place::default(), None).unwrap().id
}

pub fn timeline(b: &mut Board, name: &str, (w, h): (u32, u32), ops: Value) -> String {
    let id = b.add_timeline(name, Timeline::new(w, h, 30), Place::default()).unwrap().id;
    let ops: Vec<Op> = serde_json::from_value(ops).unwrap();
    b.try_edit(&id, None, &ops, None).and_then(|e| b.keep_edit(&e)).unwrap();
    id
}

/// Two 1080p clips, a logo, a title and music, 10 s, of the `ids` of `SOURCES`.
pub fn busy(b: &mut Board, ids: &[String]) -> String {
    let [.., big, logo, music] = ids else { unreachable!() };
    let title = b.add_text("A title over it", Place::default()).unwrap().id;
    timeline(b, "busy", (1920, 1080), json!([
        { "op": "add_track", "kind": "video", "name": "Over" },
        { "op": "add_clip", "item": big, "track": "V1", "start": 0, "duration": 5.0 },
        { "op": "add_clip", "item": big, "track": "V1", "start": 5.0, "from": 3.0, "duration": 5.0 },
        { "op": "add_clip", "item": logo, "track": "Over", "start": 1.0, "duration": 4.0 },
        { "op": "add_clip", "item": title, "track": "Over", "start": 6.0, "duration": 3.0 },
        { "op": "add_clip", "item": music, "track": "A1", "start": 0, "duration": 10.0 },
    ]))
}

/// -> its bytes, and the seconds till its first fragment had come.
pub fn gather(make: impl FnOnce(&mut (dyn FnMut(Vec<u8>) -> bool + Send)) -> Result<Vec<String>, String>) -> (Vec<u8>, f64) {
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

pub fn full<'a>(sources: &'a Sources, plan: &'a Plan, scratch: &'a Path) -> Drawing<'a> {
    Drawing { sources, plan, size: plan.size(0), scratch }
}

/// What was measured, next to its target.
#[derive(Default)]
pub struct Report(Vec<(String, f64, String, bool)>);
impl Report {
    pub fn at_most(&mut self, what: &str, v: f64, target: f64) {
        self.0.push((what.into(), (v * 1000.0).round() / 1000.0, format!("<= {target}"), v <= target));
    }

    pub fn at_least(&mut self, what: &str, v: f64, target: f64) {
        self.0.push((what.into(), (v * 1000.0).round() / 1000.0, format!(">= {target}"), v >= target));
    }

    /// Prints it all, and panics when a target is missed.
    pub fn done(self) {
        for (what, v, target, ok) in &self.0 {
            println!("{v:>9}  {target:<9} {} {what}", if *ok { " " } else { "x" });
        }
        let missed: Vec<&str> = self.0.iter().filter(|m| !m.3).map(|m| m.0.as_str()).collect();
        assert!(missed.is_empty(), "targets missed: {missed:?}");
    }
}
