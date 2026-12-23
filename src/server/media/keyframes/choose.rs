use super::measure::Feat;

// Tuned on a real board's 251 videos: CLIP judged how close every 3rd frame is to its nearest keyframe.
// Times are in seconds, differences from 0 (the same) to 1.

/// Raise it when what's chosen changes: boards then take their keyframes again.
pub const VERSION: u32 = 2;
const MIN_SHOT: f64 = 0.25;
const CUT_RATIO: f32 = 5.436092;
const CUT_MIN: f32 = 0.118826;
const CUT_WINDOW: usize = 5;
const NOVELTY: f32 = 0.193591;
const MIN_GAP: f64 = 0.15;
const MAX_GAP: f64 = 1.839359;
const MAX_GAP_CHANGE: f32 = 0.005;
const SAME_PICTURE: u32 = 11;
const PER_SECOND: f64 = 3.540542;
const MAX_FRAMES: usize = 120;
const SHARPEST_OF: usize = 7;
pub const BLANK: f32 = 4.474645;

fn diff(a: &Feat, b: &Feat) -> f32 {
    let luma = a.thumb.iter().zip(&b.thumb).map(|(x, y)| x.abs_diff(*y) as u32).sum::<u32>() as f32 / (255.0 * a.thumb.len() as f32);
    let hist = a.hist.iter().zip(&b.hist).map(|(x, y)| (x - y).abs()).sum::<f32>() / 6.0;
    (luma + hist) / 2.0
}

/// -> indexes into `f`, which must be in display order.
pub fn choose(f: &[Feat]) -> Vec<usize> {
    let n = f.len();
    if n == 0 {
        return vec![];
    }
    let shots = shots(f);
    let length = f[n - 1].t - f[0].t;
    let cap = ((length * PER_SECOND).ceil() as usize).clamp(1, MAX_FRAMES);
    let mut bar = NOVELTY;
    let mut keep = vec![];
    for _ in 0..12 {
        keep = distinct(f, &novel(f, &shots, bar));
        if keep.len() <= cap {
            break;
        }
        bar *= 1.25;
    }
    if keep.len() > cap {
        // Only with very many cuts: each shot keeps a frame, whatever the bar.
        keep = (0..cap).map(|k| keep[k * keep.len() / cap]).collect();
    }
    keep
}

/// (first frame, end) of each shot.
fn shots(f: &[Feat]) -> Vec<(usize, usize)> {
    let n = f.len();
    let step: Vec<f32> = (0..n).map(|i| if i == 0 { 0.0 } else { diff(&f[i - 1], &f[i]) }).collect();
    let mut starts = vec![0];
    for i in 1..n {
        let around: Vec<f32> = (i.saturating_sub(CUT_WINDOW).max(1)..(i + CUT_WINDOW + 1).min(n)).filter(|&j| j != i).map(|j| step[j]).collect();
        let usual = if around.is_empty() { 0.0 } else { around.iter().sum::<f32>() / around.len() as f32 };
        if step[i] >= CUT_MIN && step[i] >= CUT_RATIO * usual.max(0.005) && f[i].t - f[*starts.last().unwrap()].t >= MIN_SHOT {
            starts.push(i);
        }
    }
    starts.iter().enumerate().map(|(k, &s)| (s, starts.get(k + 1).copied().unwrap_or(n))).collect()
}

fn blank(f: &[Feat], i: usize) -> bool {
    f[i].spread < BLANK
}

fn sharpest(f: &[Feat], from: usize, end: usize) -> usize {
    (from..(from + SHARPEST_OF).min(end)).filter(|&i| !blank(f, i))
        .fold(None, |best: Option<usize>, i| match best { Some(b) if f[b].sharp >= f[i].sharp => Some(b), _ => Some(i) })
        .unwrap_or(from)
}

fn novel(f: &[Feat], shots: &[(usize, usize)], bar: f32) -> Vec<usize> {
    let mut keep: Vec<usize> = vec![];
    for &(s, e) in shots {
        // A shot that fades in starts where there's something to see.
        let mut last = sharpest(f, (s..e).find(|&i| !blank(f, i)).unwrap_or(s), e);
        let shot_start = keep.len();
        keep.push(last);
        let mut i = last + 1;
        while i < e {
            let gap = f[i].t - f[last].t;
            if gap < MIN_GAP || blank(f, i) {
                i += 1;
                continue;
            }
            let d = keep[shot_start..].iter().map(|&k| diff(&f[i], &f[k])).fold(f32::INFINITY, f32::min);
            if d >= bar || (gap >= MAX_GAP && d >= MAX_GAP_CHANGE) {
                last = sharpest(f, i, e);
                keep.push(last);
                i = last + 1;
            } else {
                i += 1;
            }
        }
    }
    keep
}

fn distinct(f: &[Feat], keep: &[usize]) -> Vec<usize> {
    let mut kept: Vec<usize> = vec![];
    for &i in keep {
        if !kept.iter().any(|&k| (f[k].hash ^ f[i].hash).count_ones() <= SAME_PICTURE) {
            kept.push(i);
        }
    }
    kept
}

const POSTER_SPREAD: f32 = 12.0;

/// -> an index into `keep`: past a fade from black.
pub fn poster_of(f: &[Feat], keep: &[usize]) -> usize {
    keep.iter().position(|&i| f[i].spread > POSTER_SPREAD).unwrap_or(0)
}
