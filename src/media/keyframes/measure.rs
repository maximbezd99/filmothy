//! What's measured of each frame: a tiny grey copy, colour histograms,
//! sharpness, a fingerprint and how much the brightness varies.

const TW: usize = 64;
const TH: usize = 36;

/// What's measured of each frame.
pub struct Feat {
    /// Display time, seconds.
    pub t: f64,
    /// Which sample of the file (decode order).
    pub sample: u32,
    pub thumb: Vec<u8>,
    /// Y, U and V histograms (16 bins each), each summing to 1.
    pub hist: [f32; 48],
    pub sharp: f32,
    pub hash: u64,
    /// How much the brightness varies: near 0 for a blank frame.
    pub spread: f32,
}

pub struct Yuv<'a> {
    pub w: usize,
    pub h: usize,
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
}

/// Average of the `w`×`h` plane over a `tw`×`th` grid.
pub fn shrink(p: &[u8], w: usize, h: usize, tw: usize, th: usize) -> Vec<u8> {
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

pub fn measure(f: &Yuv, t: f64, sample: u32) -> Feat {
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

