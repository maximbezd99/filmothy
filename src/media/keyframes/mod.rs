//! A video's keyframes: its poster, and what assistants and search look at instead of the video.
//! Decoded here, H.264 only: for other videos, the first browser to show one sends a poster.

mod choose;
mod decode;
mod measure;

pub use choose::{BLANK, VERSION, choose};
pub use measure::{Feat, shrink};

use decode::{decode, open, to_rgb};
use image::codecs::jpeg::JpegEncoder;
use measure::measure;
use std::{fs, path::{Path, PathBuf}};

const STILL_EDGE: u32 = 1280;

/// Blocking. -> each still's time in seconds and its file, and which one is the poster.
pub fn take(video: &Path, dir: &Path) -> Result<(Vec<(f64, PathBuf)>, usize), String> {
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

    let wanted: std::collections::HashMap<u32, f64> = keep.iter().map(|&i| (feats[i].sample, feats[i].t - t0)).collect();
    // Made in a new folder that then takes the old one's place: the old stills are shown until then.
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
