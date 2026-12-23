//! Several pictures in one, each with its number, so that many can be looked at in one go.

use image::{Rgb, RgbImage, imageops::{self, FilterType}};
use std::path::PathBuf;

/// The longest side of a picture an assistant sees whole.
const EDGE: u32 = 1568;
const GAP: u32 = 8;
const BAR: u32 = 22;
const PAPER: Rgb<u8> = Rgb([38, 38, 40]);
const BLANK: Rgb<u8> = Rgb([70, 70, 74]);
const INK: Rgb<u8> = Rgb([255, 255, 255]);

pub struct Tile {
    /// `None`, or one that can't be read: an empty box.
    pub file: Option<PathBuf>,
    /// Digits, `#`, `.`, `-` and `s` only.
    pub label: String,
}

/// Something on a map: where it is on the page, and what's drawn there.
pub struct Spot {
    pub at: [f64; 4],
    pub fill: [u8; 3],
    pub tile: Tile,
}

/// 5×7 dots each, a row per byte.
fn glyph(c: char) -> [u8; 7] {
    match c {
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [31, 2, 4, 2, 1, 17, 14],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 30, 1, 1, 17, 14],
        '6' => [6, 8, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 2, 12],
        '#' => [10, 10, 31, 10, 31, 10, 10],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        's' => [0, 0, 14, 16, 14, 1, 30],
        _ => [0; 7],
    }
}

fn label_width(text: &str, dot: u32) -> u32 {
    text.chars().count() as u32 * 6 * dot
}

fn write(out: &mut RgbImage, (x, y): (u32, u32), text: &str, dot: u32) {
    for (n, c) in text.chars().enumerate() {
        for (row, bits) in glyph(c).into_iter().enumerate() {
            for col in (0..5).filter(|col| bits & (16 >> col) != 0) {
                fill(out, [x + (n as u32 * 6 + col) * dot, y + row as u32 * dot, dot, dot], INK);
            }
        }
    }
}

fn fill(out: &mut RgbImage, [x, y, w, h]: [u32; 4], color: Rgb<u8>) {
    for py in y..(y + h).min(out.height()) {
        for px in x..(x + w).min(out.width()) {
            out.put_pixel(px, py, color);
        }
    }
}

fn load(file: &PathBuf, (w, h): (u32, u32)) -> Option<RgbImage> {
    let img = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(img.resize(w.max(1), h.max(1), FilterType::Triangle).to_rgb8())
}

/// Each picture as large as fits its box, read on several threads.
fn load_all(wanted: &[(&Tile, (u32, u32))]) -> Vec<Option<RgbImage>> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 8));
    std::thread::scope(|s| {
        let parts: Vec<_> = wanted.chunks(wanted.len().div_ceil(threads).max(1))
            .map(|part| s.spawn(move || part.iter().map(|(t, size)| t.file.as_ref().and_then(|f| load(f, *size))).collect::<Vec<_>>())).collect();
        parts.into_iter().zip(wanted.chunks(wanted.len().div_ceil(threads).max(1)))
            .flat_map(|(p, part)| p.join().unwrap_or_else(|_| vec![None; part.len()])).collect()
    })
}

/// How many across make the tiles largest, and their size.
fn grid(n: u32, shape: f64) -> (u32, u32, u32) {
    (1..=n.max(1)).map(|cols| {
        let rows = n.max(1).div_ceil(cols);
        let w = ((EDGE - GAP) / cols).saturating_sub(GAP) as f64;
        let h = ((EDGE - GAP) / rows).saturating_sub(GAP + BAR) as f64;
        let w = w.min(h * shape).max(8.0);
        (cols, w as u32, (w / shape).max(8.0) as u32)
    }).max_by_key(|(_, w, h)| w * h).unwrap()
}

/// `shapes`: width / height of each, where it's known. -> a JPEG; the number of each is above it.
pub fn sheet(tiles: &[Tile], shapes: &[f64]) -> Result<Vec<u8>, String> {
    let mut sorted = shapes.to_vec();
    sorted.sort_by(f64::total_cmp);
    let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(1.0).clamp(0.4, 2.5);
    let (cols, w, h) = grid(tiles.len() as u32, usual);
    let rows = (tiles.len() as u32).div_ceil(cols);
    let mut out = RgbImage::from_pixel(cols * (w + GAP) + GAP, rows * (h + BAR + GAP) + GAP, PAPER);
    let pictures = load_all(&tiles.iter().map(|t| (t, (w, h))).collect::<Vec<_>>());
    for (n, (tile, picture)) in tiles.iter().zip(pictures).enumerate() {
        let (x, y) = (GAP + n as u32 % cols * (w + GAP), GAP + n as u32 / cols * (h + BAR + GAP));
        write(&mut out, (x, y + 3), &tile.label, 2);
        match picture {
            Some(p) => imageops::replace(&mut out, &p, x.into(), (y + BAR).into()),
            None => fill(&mut out, [x, y + BAR, w, h], BLANK),
        }
    }
    jpeg(&out)
}

fn scale(area: [f64; 4]) -> f64 {
    (EDGE as f64 / area[2].max(area[3])).min(1.0)
}

/// Whether a picture this wide can be made out on a map of this area: others are drawn as a box.
pub fn is_seen(area: [f64; 4], w: f64) -> bool {
    w * scale(area) >= 24.0
}

/// A page's part as it's laid out: pictures where they are, everything else as a box; `zones` as outlines.
pub fn map(area: [f64; 4], spots: &[Spot], zones: &[([f64; 4], [u8; 3])]) -> Result<Vec<u8>, String> {
    let scale = scale(area);
    let size = |v: f64| ((v * scale).ceil() as u32).clamp(1, EDGE);
    let mut out = RgbImage::from_pixel(size(area[2]), size(area[3]), PAPER);
    let place = |[x, y, w, h]: [f64; 4]| {
        let (x0, y0) = (((x - area[0]) * scale).max(0.0), ((y - area[1]) * scale).max(0.0));
        let (x1, y1) = ((x + w - area[0]) * scale, (y + h - area[1]) * scale);
        [x0 as u32, y0 as u32, (x1 - x0).max(1.0) as u32, (y1 - y0).max(1.0) as u32]
    };
    for (at, color) in zones {
        let [x, y, w, h] = place(*at);
        for edge in [[x, y, w, 3], [x, (y + h).saturating_sub(3), w, 3], [x, y, 3, h], [(x + w).saturating_sub(3), y, 3, h]] {
            fill(&mut out, edge, Rgb(*color));
        }
    }
    let whole = |s: &Spot| ((s.at[2] * scale) as u32, (s.at[3] * scale) as u32);
    let shown: Vec<usize> = (0..spots.len()).filter(|&n| spots[n].tile.file.is_some()).collect();
    let mut pictures: Vec<Option<RgbImage>> = vec![None; spots.len()];
    for (n, p) in shown.iter().zip(load_all(&shown.iter().map(|&n| (&spots[n].tile, whole(&spots[n]))).collect::<Vec<_>>())) {
        pictures[*n] = p;
    }
    for (s, picture) in spots.iter().zip(pictures) {
        let at = place(s.at);
        match picture {
            Some(p) => imageops::replace(&mut out, &p, ((s.at[0] - area[0]) * scale) as i64, ((s.at[1] - area[1]) * scale) as i64),
            None => fill(&mut out, at, Rgb(s.fill)),
        }
    }
    for s in spots {
        let [x, y, w, h] = place(s.at);
        let dot = if w >= 160 { 2 } else { 1 };
        let (lw, lh) = (label_width(&s.tile.label, dot) + 2 * dot, 9 * dot);
        if lw <= w + 4 && lh <= h + 2 {
            fill(&mut out, [x, y, lw, lh], Rgb([0, 0, 0]));
            write(&mut out, (x + dot, y + dot), &s.tile.label, dot);
        }
    }
    jpeg(&out)
}

/// One picture, no larger than can be seen whole.
pub fn one(file: &PathBuf) -> Option<Vec<u8>> {
    let (w, h) = imagesize::size(file).ok().map(|s| (s.width as u32, s.height as u32))?;
    let scale = (EDGE as f64 / w.max(h) as f64).min(1.0);
    jpeg(&load(file, ((w as f64 * scale) as u32, (h as f64 * scale) as u32))?).ok()
}

fn jpeg(img: &RgbImage) -> Result<Vec<u8>, String> {
    let mut out = vec![];
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82)).map_err(|e| e.to_string())?;
    Ok(out)
}
