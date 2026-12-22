//! Frames are put together in YUV 4:2:0 (BT.709, limited range: what's encoded), not RGB.
//! A video's frames come from ffmpeg as YUV and go to the encoder as YUV, so a frame that's
//! just one video is copied, never converted; a picture or title is turned into YUV once.
//! (Mixing is linear, so mixing in YUV is mixing in RGB, but for rounding; colours are
//! halved each way, so the see-through edge of what's on top is too, for colour.)

use super::compose::Canvas;
use super::color::{chroma, luma, yuv420_to_rgba};

/// Pixels looked at together: a run that's all opaque is copied, all clear skipped.
const RUN: usize = 32;

/// A layer's picture as it's drawn: `size` large, its top left at `at` in the frame (all even).
/// Its planes, one after another: Y, U, V (half as wide and high), and if it can be see-through,
/// A, then A again at half size (for U and V).
#[derive(Clone, Debug, Default)]
pub struct Pic {
    pub px: Vec<u8>,
    pub size: (usize, usize),
    pub at: (usize, usize),
    pub alpha: bool,
}

/// Bytes of a picture `w`×`h` (see `Pic`).
pub fn pic_len((w, h): (usize, usize), alpha: bool) -> usize {
    let (y, c) = (w * h, (w / 2) * (h / 2));
    if alpha { 2 * y + 3 * c } else { y + 2 * c }
}

/// A picture's planes: Y, U, V, and (if it has them) A and half-sized A.
type Planes<'a> = (&'a [u8], &'a [u8], &'a [u8], Option<(&'a [u8], &'a [u8])>);

impl Pic {
    fn planes(&self) -> Planes<'_> {
        let (w, h) = self.size;
        let (y, c) = (w * h, (w / 2) * (h / 2));
        let (ys, rest) = self.px.split_at(y);
        let (us, rest) = rest.split_at(c);
        let (vs, rest) = rest.split_at(c);
        (ys, us, vs, self.alpha.then(|| rest.split_at(y)).map(|(a, rest)| (a, &rest[..c])))
    }

    /// A picture the size of the frame (RGBA, not premultiplied), as drawn: only the part
    /// of it that isn't see-through is kept, and none of its alpha if that's all opaque.
    pub fn of_rgba(px: &[u8], (w, h): (u32, u32)) -> Pic {
        let (w, h) = (w as usize, h as usize);
        let seen = |x: usize, y: usize| px[(y * w + x) * 4 + 3] > 0;
        let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| seen(x, y))).collect();
        let (Some(&top), Some(&bottom)) = (rows.first(), rows.last()) else { return Pic::default() };
        let left = rows.iter().filter_map(|&y| (0..w).find(|&x| seen(x, y))).min().unwrap_or(0);
        let right = rows.iter().filter_map(|&y| (0..w).rfind(|&x| seen(x, y))).max().unwrap_or(0);
        // (even, as U and V are halved)
        let (x0, y0) = (left & !1, top & !1);
        let (x1, y1) = (((right + 2) & !1).min(w), ((bottom + 2) & !1).min(h));
        let (pw, ph) = (x1 - x0, y1 - y0);
        let opaque = (y0..y1).all(|y| (x0..x1).all(|x| px[(y * w + x) * 4 + 3] == 255));
        let mut out = vec![0u8; pic_len((pw, ph), !opaque)];
        let (cw, ch) = (pw / 2, ph / 2);
        let (ys, rest) = out.split_at_mut(pw * ph);
        let (us, rest) = rest.split_at_mut(cw * ch);
        let (vs, rest) = rest.split_at_mut(cw * ch);
        let (al, al2) = rest.split_at_mut(if opaque { 0 } else { pw * ph });
        for y in 0..ph {
            for x in 0..pw {
                let p = &px[((y0 + y) * w + x0 + x) * 4..][..4];
                ys[y * pw + x] = luma(p[0], p[1], p[2]);
                if !opaque { al[y * pw + x] = p[3] }
            }
        }
        for y in 0..ch {
            for x in 0..cw {
                // (U and V of what's seen: each pixel's colour as much as it's seen)
                let (mut sum, mut a) = ([0u32; 3], 0u32);
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = &px[((y0 + 2 * y + dy) * w + x0 + 2 * x + dx) * 4..][..4];
                    (0..3).for_each(|i| sum[i] += p[i] as u32 * p[3] as u32);
                    a += p[3] as u32;
                }
                let avg = |s: u32| (s + a / 2).checked_div(a).unwrap_or(0) as u8;
                (us[y * cw + x], vs[y * cw + x]) = chroma(avg(sum[0]), avg(sum[1]), avg(sum[2]));
                if !opaque { al2[y * cw + x] = ((a + 2) / 4) as u8 }
            }
        }
        Pic { px: out, size: (pw, ph), at: (x0, y0), alpha: !opaque }
    }

    /// Fill in the half-sized alpha from the full one (each the average of four).
    pub fn halve_alpha(&mut self) {
        let (w, h) = self.size;
        let (full, half) = self.px[w * h + 2 * (w / 2) * (h / 2)..].split_at_mut(w * h);
        for (y, row) in half.chunks_exact_mut(w / 2).enumerate() {
            let (a, b) = (&full[2 * y * w..][..w], &full[(2 * y + 1) * w..][..w]);
            for (x, o) in row.iter_mut().enumerate() {
                *o = ((a[2 * x] as u32 + a[2 * x + 1] as u32 + b[2 * x] as u32 + b[2 * x + 1] as u32 + 2) / 4) as u8;
            }
        }
    }
}

/// A frame being put together: YUV 4:2:0, `w`×`h` (both even).
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Frame {
    pub fn new((w, h): (u32, u32)) -> Frame {
        let (w, h) = (w as usize, h as usize);
        Frame { w, h, px: vec![0; pic_len((w, h), false)] }
    }

    /// Whether `p` hides all of it.
    pub fn covered_by(&self, p: &Pic) -> bool {
        !p.alpha && p.at == (0, 0) && p.size == (self.w, self.h)
    }

    /// Just the background (RGB).
    pub fn fill(&mut self, bg: [u8; 3]) {
        let (y, (u, v)) = (luma(bg[0], bg[1], bg[2]), chroma(bg[0], bg[1], bg[2]));
        let (ys, uv) = self.px.split_at_mut(self.w * self.h);
        let (us, vs) = uv.split_at_mut(uv.len() / 2);
        ys.fill(y);
        us.fill(u);
        vs.fill(v);
    }

    /// `p` over what's there.
    pub fn draw(&mut self, p: &Pic) {
        let (w, h) = (self.w, self.h);
        let (pw, ph) = (p.size.0.min(w.saturating_sub(p.at.0)), p.size.1.min(h.saturating_sub(p.at.1)));
        if pw < 2 || ph < 2 {
            return;
        }
        let (ys, us, vs, al) = p.planes();
        let (dy, duv) = self.px.split_at_mut(w * h);
        let (du, dv) = duv.split_at_mut(duv.len() / 2);
        let (x, y) = (p.at.0 & !1, p.at.1 & !1);
        let full = (ys, dy, (x, y), (pw, ph), p.size.0, w);
        let half = |s, d| (s, d, (x / 2, y / 2), (pw / 2, ph / 2), p.size.0 / 2, w / 2);
        match al {
            None => { copy(full); copy(half(us, du)); copy(half(vs, dv)) }
            Some((a, a2)) => { mix(full, a); mix(half(us, du), a2); mix(half(vs, dv), a2) }
        }
    }

    /// As RGBA, to look at.
    pub fn rgba(&self) -> Canvas {
        let mut c = Canvas { w: self.w as u32, h: self.h as u32, px: vec![0; self.w * self.h * 4] };
        yuv420_to_rgba(&self.px, (self.w, self.h), &mut c.px);
        c
    }
}

/// A plane of a picture and of the frame: (picture's, frame's, where in the frame, the size
/// drawn, the picture's row length, the frame's).
type Onto<'a> = (&'a [u8], &'a mut [u8], (usize, usize), (usize, usize), usize, usize);

fn copy((s, d, (x, y), (w, h), sw, dw): Onto) {
    for r in 0..h {
        d[(y + r) * dw + x..][..w].copy_from_slice(&s[r * sw..][..w]);
    }
}

fn mix((s, d, (x, y), (w, h), sw, dw): Onto, a: &[u8]) {
    for r in 0..h {
        let (d, s, a) = (&mut d[(y + r) * dw + x..][..w], &s[r * sw..][..w], &a[r * sw..][..w]);
        for ((d, s), a) in d.chunks_mut(RUN).zip(s.chunks(RUN)).zip(a.chunks(RUN)) {
            if a.iter().all(|&a| a == 0) {
                continue;
            }
            if a.iter().all(|&a| a == 255) {
                d.copy_from_slice(s);
                continue;
            }
            for ((d, &s), &a) in d.iter_mut().zip(s).zip(a) {
                let a = a as u32;
                *d = ((s as u32 * a + *d as u32 * (255 - a) + 127) / 255) as u8;
            }
        }
    }
}
