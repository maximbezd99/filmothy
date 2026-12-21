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

use crate::board::{FRAMES_DIR, sanitize};
use image::{RgbImage, codecs::jpeg::JpegEncoder, imageops};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
};
use utoipa::ToSchema;

/// A still the server took from a video.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, ToSchema)]
pub struct Keyframe {
    /// When in the video, in seconds.
    pub t: f64,
    /// The JPEG, relative to the board folder.
    pub file: String,
}

// ---------- the choice ----------

// Tuned on a real board's 251 videos (36 min) to keep as much of what they
// show as before with a quarter fewer frames: a judge model (CLIP) checked how
// close every 3rd frame is to its nearest keyframe.

/// What these settings choose: boards with keyframes from older ones take them again.
pub const VERSION: u32 = 2;
/// Shots shorter than this aren't cut again (flashes, dissolves).
const MIN_SHOT: f64 = 0.25;
/// A cut is a difference this many times the ones around it…
const CUT_RATIO: f32 = 5.436092;
/// …and at least this big.
const CUT_MIN: f32 = 0.118826;
/// Frames on each side of a frame whose differences it's compared with.
const CUT_WINDOW: usize = 5;
/// How different from every frame kept in its shot a frame must be to be kept.
const NOVELTY: f32 = 0.193591;
/// Kept frames are at least this far apart (seconds): at most ~6 a second.
const MIN_GAP: f64 = 0.15;
/// Something that changes slowly still gets a frame this often (seconds)…
const MAX_GAP: f64 = 1.839359;
/// …if it changed at least this much.
const MAX_GAP_CHANGE: f32 = 0.005;
/// Fingerprints this close (bits of 64) are the same picture.
const SAME_PICTURE: u32 = 11;
/// At most this many frames per second of video, on average…
const PER_SECOND: f64 = 3.540542;
/// …and this many in all.
const MAX_FRAMES: usize = 120;
/// How many frames after a chosen one may be taken instead, if sharper.
const SHARPEST_OF: usize = 7;
/// Frames with less contrast than this (blank, a fade) are never chosen,
/// unless a shot has nothing else.
pub(crate) const BLANK: f32 = 4.474645;

const TW: usize = 64;
const TH: usize = 36;

/// What's measured of each frame.
pub(crate) struct Feat {
    /// Display time, seconds.
    pub(crate) t: f64,
    /// Which sample of the file (decode order).
    pub(crate) sample: u32,
    pub(crate) thumb: Vec<u8>,
    /// Y, U and V histograms (16 bins each), each summing to 1.
    pub(crate) hist: [f32; 48],
    pub(crate) sharp: f32,
    pub(crate) hash: u64,
    /// How much the brightness varies: near 0 for a blank frame.
    pub(crate) spread: f32,
}

/// 0 (the same) to 1: brightness and colour difference of two frames.
fn diff(a: &Feat, b: &Feat) -> f32 {
    let luma = a.thumb.iter().zip(&b.thumb).map(|(x, y)| x.abs_diff(*y) as u32).sum::<u32>() as f32 / (255.0 * a.thumb.len() as f32);
    let hist = a.hist.iter().zip(&b.hist).map(|(x, y)| (x - y).abs()).sum::<f32>() / 6.0;
    (luma + hist) / 2.0
}

/// Which frames to keep (indexes into `f`, which is in display order).
pub(crate) fn choose(f: &[Feat]) -> Vec<usize> {
    let n = f.len();
    if n == 0 {
        return vec![];
    }
    // Cuts.
    let step: Vec<f32> = (0..n).map(|i| if i == 0 { 0.0 } else { diff(&f[i - 1], &f[i]) }).collect();
    let mut starts = vec![0];
    for i in 1..n {
        let around: Vec<f32> = (i.saturating_sub(CUT_WINDOW).max(1)..(i + CUT_WINDOW + 1).min(n)).filter(|&j| j != i).map(|j| step[j]).collect();
        let usual = if around.is_empty() { 0.0 } else { around.iter().sum::<f32>() / around.len() as f32 };
        if step[i] >= CUT_MIN && step[i] >= CUT_RATIO * usual.max(0.005) && f[i].t - f[*starts.last().unwrap()].t >= MIN_SHOT {
            starts.push(i);
        }
    }
    let shots: Vec<(usize, usize)> = starts.iter().enumerate().map(|(k, &s)| (s, starts.get(k + 1).copied().unwrap_or(n))).collect();
    let blank = |i: usize| f[i].spread < BLANK;
    // The sharpest of a few frames from `from` that isn't blank (the earliest
    // of equally sharp ones); `from` if all are.
    let sharpest = |from: usize, end: usize| {
        (from..(from + SHARPEST_OF).min(end)).filter(|&i| !blank(i))
            .fold(None, |best: Option<usize>, i| match best { Some(b) if f[b].sharp >= f[i].sharp => Some(b), _ => Some(i) })
            .unwrap_or(from)
    };

    let length = f[n - 1].t - f[0].t;
    let cap = ((length * PER_SECOND).ceil() as usize).clamp(1, MAX_FRAMES);
    let mut bar = NOVELTY;
    let mut keep: Vec<usize> = vec![];
    for _ in 0..12 {
        keep.clear();
        for &(s, e) in &shots {
            // (a shot that fades in starts where there's something to see)
            let mut last = sharpest((s..e).find(|&i| !blank(i)).unwrap_or(s), e);
            let shot_start = keep.len();
            keep.push(last);
            let mut i = last + 1;
            while i < e {
                let gap = f[i].t - f[last].t;
                if gap < MIN_GAP || blank(i) {
                    i += 1;
                    continue;
                }
                // (how new it is: its difference from the closest kept in this shot)
                let d = keep[shot_start..].iter().map(|&k| diff(&f[i], &f[k])).fold(f32::INFINITY, f32::min);
                if d >= bar || (gap >= MAX_GAP && d >= MAX_GAP_CHANGE) {
                    last = sharpest(i, e);
                    keep.push(last);
                    i = last + 1;
                } else {
                    i += 1;
                }
            }
        }
        // Near-copies of what's kept already.
        let mut kept: Vec<usize> = vec![];
        for &i in &keep {
            if !kept.iter().any(|&k| (f[k].hash ^ f[i].hash).count_ones() <= SAME_PICTURE) {
                kept.push(i);
            }
        }
        keep = kept;
        if keep.len() <= cap {
            break;
        }
        bar *= 1.25;
    }
    if keep.len() > cap {
        // (only with very many cuts) evenly among them
        keep = (0..cap).map(|k| keep[k * keep.len() / cap]).collect();
    }
    keep
}

/// The frame to show on the board: the first that isn't blank (a fade from black).
fn poster_of(f: &[Feat], keep: &[usize]) -> usize {
    keep.iter().position(|&i| f[i].spread > 12.0).unwrap_or(0)
}

// ---------- measuring ----------

struct Yuv<'a> {
    w: usize,
    h: usize,
    y: &'a [u8],
    u: &'a [u8],
    v: &'a [u8],
}

/// Average of the `w`×`h` plane over a `tw`×`th` grid.
pub(crate) fn shrink(p: &[u8], w: usize, h: usize, tw: usize, th: usize) -> Vec<u8> {
    let mut out = vec![0u8; tw * th];
    for ty in 0..th {
        let (y0, y1) = (ty * h / th, ((ty + 1) * h / th).max(ty * h / th + 1).min(h));
        for tx in 0..tw {
            let (x0, x1) = (tx * w / tw, ((tx + 1) * w / tw).max(tx * w / tw + 1).min(w));
            let mut sum = 0u32;
            for y in y0..y1 {
                sum += p[y * w + x0..y * w + x1].iter().map(|&v| v as u32).sum::<u32>();
            }
            out[ty * tw + tx] = (sum / ((y1 - y0) * (x1 - x0)) as u32) as u8;
        }
    }
    out
}

fn measure(f: &Yuv, t: f64, sample: u32) -> Feat {
    // One pass over the whole picture: a 256-wide copy; the rest from that.
    let (sw, sh) = (256usize, (256 * f.h / f.w).clamp(8, 512));
    let small = shrink(f.y, f.w, f.h, sw, sh);
    let thumb = shrink(&small, sw, sh, TW, TH);
    let mut hist = [0f32; 48];
    let (cw, ch) = (f.w / 2, f.h / 2);
    let every = (cw * ch / 4096).max(1);   // (some 4000 points of colour are plenty)
    for (k, plane) in [&small[..], &f.u[..cw * ch], &f.v[..cw * ch]].into_iter().enumerate() {
        let step = if k == 0 { 1 } else { every };
        let mut n = 0.0;
        for &v in plane.iter().step_by(step) {
            hist[k * 16 + (v >> 4) as usize] += 1.0;
            n += 1.0;
        }
        for b in &mut hist[k * 16..k * 16 + 16] {
            *b /= n;
        }
    }
    // Sharpness: how much a Laplacian varies, on the small copy.
    let (mut sum, mut sq, mut n) = (0f64, 0f64, 0f64);
    for y in 1..sh - 1 {
        let (up, row, down) = (&small[(y - 1) * sw..y * sw], &small[y * sw..(y + 1) * sw], &small[(y + 1) * sw..(y + 2) * sw]);
        for x in 1..sw - 1 {
            let l = 4.0 * row[x] as f64 - row[x - 1] as f64 - row[x + 1] as f64 - up[x] as f64 - down[x] as f64;
            sum += l;
            sq += l * l;
            n += 1.0;
        }
    }
    let sharp = (sq / n - (sum / n).powi(2)) as f32;
    // Fingerprint (dHash): is each of 8×8 cells brighter than the one to its right?
    let g = shrink(&thumb, TW, TH, 9, 8);
    let mut hash = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            hash = (hash << 1) | (g[y * 9 + x] > g[y * 9 + x + 1]) as u64;
        }
    }
    let mean = thumb.iter().map(|&v| v as f32).sum::<f32>() / thumb.len() as f32;
    let spread = (thumb.iter().map(|&v| (v as f32 - mean).powi(2)).sum::<f32>() / thumb.len() as f32).sqrt();
    Feat { t, sample, thumb, hist, sharp, hash, spread }
}

// ---------- decoding ----------

/// An H.264 track in an MP4 or MOV file.
struct Source {
    mp4: mp4::Mp4Reader<BufReader<File>>,
    track: u32,
    samples: u32,
    timescale: f64,
    /// SPS and PPS, as Annex B.
    params: Vec<u8>,
    length_size: usize,
}

fn open(path: &Path) -> Result<Source, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mp4 = mp4::Mp4Reader::read_header(BufReader::new(f), size).map_err(|_| "not an MP4 or MOV file".to_string())?;
    let (track, t) = mp4.tracks().iter().find(|(_, t)| t.media_type().ok() == Some(mp4::MediaType::H264))
        .map(|(id, t)| (*id, t)).ok_or("no H.264 video in it")?;
    let mut params = vec![];
    for ps in [t.sequence_parameter_set(), t.picture_parameter_set()] {
        params.extend_from_slice(&[0, 0, 0, 1]);
        params.extend_from_slice(ps.map_err(|_| "no H.264 parameters")?);
    }
    let length_size = t.trak.mdia.minf.stbl.stsd.avc1.as_ref().map_or(4, |a| (a.avcc.length_size_minus_one & 3) as usize + 1);
    let samples = t.sample_count();
    let timescale = t.timescale().max(1) as f64;
    Ok(Source { mp4, track, samples, timescale, params, length_size })
}

/// Decode every frame, in file order: `each(sample, time, frame)`; it returns
/// false to stop. -> how many frames were decoded.
fn decode(src: &mut Source, mut each: impl FnMut(u32, f64, &Yuv) -> bool) -> usize {
    let mut dec = rusty_h264_decoder::Decoder::new();
    let mut done = 0;
    for s in 1..=src.samples {
        let Ok(Some(sample)) = src.mp4.read_sample(src.track, s) else { continue };
        let t = (sample.start_time as i64 + sample.rendering_offset as i64) as f64 / src.timescale;
        let mut au = if s == 1 || sample.is_sync { src.params.clone() } else { vec![] };
        let (b, ls) = (&sample.bytes[..], src.length_size);
        let mut i = 0;
        while i + ls <= b.len() {
            let len = b[i..i + ls].iter().fold(0usize, |n, &x| (n << 8) | x as usize);
            let end = (i + ls + len).min(b.len());
            au.extend_from_slice(&[0, 0, 0, 1]);
            au.extend_from_slice(&b[i + ls..end]);
            i = end;
        }
        if let Ok(Some(p)) = dec.decode(&au) {
            done += 1;
            let (w, h) = (p.width, p.height);
            if p.y.len() < w * h || p.u.len() < (w / 2) * (h / 2) || p.v.len() < (w / 2) * (h / 2) || w < 16 || h < 16 {
                continue;
            }
            if !each(s, t, &Yuv { w, h, y: &p.y, u: &p.u, v: &p.v }) {
                break;
            }
        }
    }
    done
}

/// The picture as RGB, at most `max_edge` pixels wide or high (BT.709, as
/// cameras and generators tag their videos; limited range).
fn to_rgb(f: &Yuv, max_edge: u32) -> RgbImage {
    let (w, h) = (f.w, f.h);
    let cw = w / 2;
    let mut img = RgbImage::new(w as u32, h as u32);
    for (y, row) in img.rows_mut().enumerate() {
        for (x, px) in row.enumerate() {
            let c = (y / 2).min(h / 2 - 1) * cw + (x / 2).min(cw - 1);
            let l = 1.164 * (f.y[y * w + x] as f32 - 16.0);
            let (u, v) = (f.u[c] as f32 - 128.0, f.v[c] as f32 - 128.0);
            let px_ = [l + 1.793 * v, l - 0.213 * u - 0.533 * v, l + 2.112 * u];
            px.0 = px_.map(|c| c.round().clamp(0.0, 255.0) as u8);
        }
    }
    let k = (max_edge as f64 / w.max(h) as f64).min(1.0);
    if k < 1.0 {
        img = imageops::resize(&img, (w as f64 * k).round() as u32, (h as f64 * k).round() as u32, imageops::FilterType::Triangle);
    }
    img
}

// ---------- the stills ----------

/// The stills are this big at most (pixels, longest edge).
const STILL_EDGE: u32 = 1280;

/// What came out of a video.
pub struct Taken {
    pub frames: Vec<Keyframe>,
    /// Which of them is the poster.
    pub poster: usize,
}

/// The folder (relative to the board) of a video file's stills.
pub fn folder_for(video: &str) -> String {
    let stem = Path::new(video).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{FRAMES_DIR}/{}-{:08x}", sanitize(&stem, "video"), crate::thumbs::hash_bytes(video.as_bytes()) as u32)
}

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
    let poster = poster_of(&feats, &keep);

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

/// `take` for a video on a board: its stills go in the board's frames folder.
pub fn take_for_board(root: &Path, video: &str) -> Result<Taken, String> {
    let folder = folder_for(video);
    let (stills, poster) = take(&root.join(video), &root.join(&folder))?;
    let frames = stills.iter().map(|(t, p)| Keyframe {
        t: (t * 1000.0).round() / 1000.0,
        file: format!("{folder}/{}", p.file_name().unwrap().to_string_lossy()),
    }).collect();
    Ok(Taken { frames, poster })
}

// ---------- in the background ----------

use crate::ops::Shared;
use std::{collections::HashSet, sync::{Mutex, OnceLock}};

static APP: OnceLock<Shared> = OnceLock::new();
/// Video files being worked on now.
static BUSY: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Called once the app runs: from then on videos get their keyframes.
pub fn start(s: &Shared) {
    let _ = APP.set(s.clone());
    let s = s.clone();
    tokio::spawn(async move {
        if let Some(b) = s.app.lock().await.board.as_ref() {
            kick(b);
        }
    });
}

/// Videos worked on at once (each on one thread).
fn workers() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1))
}

/// Take keyframes from the open board's videos that have none yet, newest
/// first, in the background. Starts workers if there's a video for them.
pub fn kick(b: &crate::board::Board) {
    if !b.wants_frames() {
        return;
    }
    let Some(s) = APP.get().cloned() else { return };
    let busy = BUSY.lock().unwrap().as_ref().map_or(0, HashSet::len);
    for _ in busy..workers() {
        tokio::spawn(work(s.clone()));
    }
}

async fn work(s: Shared) {
    loop {
        let job = {
            let app = s.app.lock().await;
            let Some(b) = app.board.as_ref() else { return };
            let mut busy = BUSY.lock().unwrap();
            let busy = busy.get_or_insert_with(HashSet::new);
            if busy.len() >= workers() {
                return;
            }
            let Some(video) = b.needs_frames(busy) else { return };
            busy.insert(video.clone());
            (b.root.clone(), video)
        };
        let (root, video) = job;
        let (r, v) = (root.clone(), video.clone());
        let taken = tokio::task::spawn_blocking(move || take_for_board(&r, &v)).await
            .unwrap_or_else(|_| Err("decoding stopped".into()))
            .unwrap_or_else(|e| {
                eprintln!("No keyframes from {video}: {e}");
                Taken { frames: vec![], poster: 0 }
            });
        let mut app = s.app.lock().await;
        let kept = match app.board.as_mut().filter(|b| b.root == root) {
            Some(b) => b.set_frames(&video, taken),
            None => Ok(()),
        };
        BUSY.lock().unwrap().get_or_insert_with(HashSet::new).remove(&video);
        if let Err(e) = kept {
            eprintln!("Couldn't keep the keyframes of {video}: {e}");
            return;
        }
    }
}
