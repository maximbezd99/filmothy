//! Keyframes: the stills the server takes from a video, where its picture
//! changes. They're the video's poster on the board, and what AI assistants
//! (and search) look at instead of the video itself.
//!
//! Videos are decoded here, in pure Rust: H.264, which is what most cameras
//! and video generators make. Others (HEVC, which iPhones record, or AV1) get
//! no keyframes, and the first browser that shows one sends its poster instead.
//!
//! How frames are chosen, without any model (the usual pieces of keyframe
//! extraction):
//! 1. Every frame is decoded and measured on a tiny copy: a 64×36 grey
//!    picture, a colour histogram, how sharp it is, and a 64-bit fingerprint.
//! 2. Cuts: a jump in the difference between neighbouring frames that is far
//!    above the differences around it (an adaptive threshold, as in
//!    PySceneDetect's AdaptiveDetector).
//! 3. Within a shot, a frame is kept when it's different enough from the last
//!    one kept (Zhang, Low & Smoliar, 1997). Fast action passes that often,
//!    several times a second; a still shot keeps only its first frame.
//!    Never closer than `MIN_GAP`, and slow changes are sampled every `MAX_GAP`.
//! 4. Of the frames around each chosen moment the sharpest is taken (motion blur).
//! 5. Near-copies of a frame already kept are dropped (cross-cutting A, B, A, B).
//! 6. At most `PER_SECOND` frames a second on average: past that, the bar in
//!    step 3 is raised until the most distinct frames are left.

mod choose;
mod decode;
mod measure;

pub use choose::{BLANK, VERSION, choose};
pub use measure::{Feat, shrink};

use decode::{decode, open, to_rgb};
use image::codecs::jpeg::JpegEncoder;
use measure::measure;
use std::{fs, path::{Path, PathBuf}};

/// The stills are this big at most (pixels, longest edge).
const STILL_EDGE: u32 = 1280;

/// Choose a video's keyframes and write them as JPEGs into `dir`, as
/// `<ms>.jpg`. Errors say why it can't be read. Takes a while: run it off the
/// async threads.
pub fn take(video: &Path, dir: &Path) -> Result<(Vec<(f64, PathBuf)>, usize), String> {
    // First pass: measure every frame.
    let mut src = open(video)?;
    let mut feats = vec![];
    let decoded = decode(&mut src, |s, t, f| {
        feats.push(measure(f, t, s));
        true
    });
    if feats.is_empty() {
        return Err(if decoded == 0 { "no frame could be decoded".into() } else { "the frames are too small".into() });
    }
    feats.sort_by(|a, b| a.t.total_cmp(&b.t));
    let t0 = feats[0].t;
    let keep = choose(&feats);
    let poster = choose::poster_of(&feats, &keep);

    // Second pass: only the frames kept, as pictures.
    let wanted: std::collections::HashMap<u32, f64> = keep.iter().map(|&i| (feats[i].sample, feats[i].t - t0)).collect();
    // (into a new folder that then takes the place of the old one, so the
    // stills shown until now stay until the new ones are there)
    let done = dir;
    let dir = &done.with_file_name(format!("{}.new", done.file_name().unwrap_or_default().to_string_lossy()));
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut src = open(video)?;
    let mut out: Vec<(f64, PathBuf)> = vec![];
    let mut failed = None;
    decode(&mut src, |s, _, f| {
        if let Some(&t) = wanted.get(&s) {
            let path = dir.join(format!("{:06}.jpg", (t * 1000.0).round() as u64));
            let mut bytes = vec![];
            match JpegEncoder::new_with_quality(&mut bytes, 85).encode_image(&to_rgb(f, STILL_EDGE)).map_err(|e| e.to_string())
                .and_then(|_| fs::write(&path, &bytes).map_err(|e| e.to_string()))
            {
                Ok(()) => out.push((t, path)),
                Err(e) => failed = Some(e),
            }
        }
        failed.is_none() && out.len() < wanted.len()
    });
    if let Some(e) = failed {
        let _ = fs::remove_dir_all(dir);
        return Err(e);
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    let poster_t = feats[keep[poster]].t - t0;
    let poster = out.iter().position(|(t, _)| (t - poster_t).abs() < 1e-6).unwrap_or(0);
    if out.is_empty() {
        let _ = fs::remove_dir_all(dir);
        return Err("no frame could be decoded".into());
    }
    let _ = fs::remove_dir_all(done);
    fs::rename(dir, done).map_err(|e| e.to_string())?;
    let out = out.into_iter().map(|(t, p)| (t, done.join(p.file_name().unwrap()))).collect();
    Ok((out, poster))
}

