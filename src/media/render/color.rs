//! Between RGB, which frames are put together in, and YUV, which video is made
//! of: limited range, with BT.709's colours (BT.601's for a source that says it's
//! in them, or is small and says nothing, as browsers take it).
//! Both ways in bands of rows, side by side.

/// Bands of rows (in pairs) for each thread: (pairs a band).
fn pairs_each(h: usize) -> usize {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    (h / 2).div_ceil(threads).max(1)
}

/// RGBA, `w`×`h` (both even), as YUV 4:2:0 in BT.709, into `out`.
pub fn rgba_to_yuv420(px: &[u8], (w, h): (usize, usize), out: &mut Vec<u8>) {
    let (cw, ch) = (w / 2, h / 2);
    out.resize(w * h + 2 * cw * ch, 0);
    let (ys, uv) = out.split_at_mut(w * h);
    let (us, vs) = uv.split_at_mut(cw * ch);
    let pairs = pairs_each(h);
    std::thread::scope(|s| {
        let bands = ys.chunks_mut(2 * w * pairs).zip(us.chunks_mut(cw * pairs)).zip(vs.chunks_mut(cw * pairs));
        for (k, ((y, u), v)) in bands.enumerate() {
            let px = &px[k * pairs * 2 * w * 4..];
            s.spawn(move || to_yuv(px, w, y, u, v));
        }
    });
}

fn to_yuv(px: &[u8], w: usize, ys: &mut [u8], us: &mut [u8], vs: &mut [u8]) {
    let luma = |p: &[u8; 4]| ((47 * p[0] as i32 + 157 * p[1] as i32 + 16 * p[2] as i32 + 128) >> 8) as u8 + 16;
    for (r, (u_row, v_row)) in us.chunks_mut(w / 2).zip(vs.chunks_mut(w / 2)).enumerate() {
        let (a, b) = (&px[2 * r * w * 4..(2 * r + 1) * w * 4], &px[(2 * r + 1) * w * 4..(2 * r + 2) * w * 4]);
        let (ya, yb) = ys[2 * r * w..(2 * r + 2) * w].split_at_mut(w);
        for (y, p) in ya.iter_mut().zip(a.as_chunks::<4>().0).chain(yb.iter_mut().zip(b.as_chunks::<4>().0)) {
            *y = luma(p);
        }
        for (((u, v), pa), pb) in u_row.iter_mut().zip(v_row.iter_mut()).zip(a.as_chunks::<8>().0).zip(b.as_chunks::<8>().0) {
            let sum = |c: usize| pa[c] as i32 + pa[4 + c] as i32 + pb[c] as i32 + pb[4 + c] as i32;
            let (r, g, bl) = (sum(0), sum(1), sum(2));
            *u = (((-26 * r - 87 * g + 112 * bl + 512) >> 10) + 128) as u8;
            *v = (((112 * r - 102 * g - 10 * bl + 512) >> 10) + 128) as u8;
        }
    }
}

/// Bytes of a YUV 4:2:0 frame `w`×`h` (with an alpha plane, or not).
pub fn yuv_len((w, h): (usize, usize), alpha: bool) -> usize {
    w * h * if alpha { 2 } else { 1 } + 2 * (w / 2) * (h / 2)
}

/// A YUV 4:2:0 frame `w`×`h` (both even; planes Y, U, V, and A if `alpha`), as
/// RGBA into `out`, a frame `out_w` wide, with its top left corner at `at`.
#[allow(clippy::too_many_arguments)]
pub fn yuv420_to_rgba(src: &[u8], (w, h): (usize, usize), alpha: bool, bt601: bool, out: &mut [u8], out_w: usize, at: (usize, usize)) {
    let (cw, ch) = (w / 2, h / 2);
    let (ys, rest) = src.split_at(w * h);
    let (us, rest) = rest.split_at(cw * ch);
    let (vs, al) = rest.split_at(cw * ch);
    let al = alpha.then_some(al);
    // (×1024: red from V; green from U and V; blue from U)
    let m = if bt601 { [1634, 401, 833, 2066] } else { [1836, 218, 546, 2163] };
    let rows = 2 * pairs_each(h);
    let out = &mut out[at.1 * out_w * 4..];
    std::thread::scope(|s| {
        for (k, o) in out.chunks_mut(rows * out_w * 4).take(h.div_ceil(rows)).enumerate() {
            let band = Band { first: k * rows, rows: rows.min(h - k * rows), w, out_w, x: at.0 };
            s.spawn(move || to_rgba(o, band, (ys, us, vs, al), m));
        }
    });
}

#[derive(Clone, Copy)]
struct Band {
    first: usize,
    rows: usize,
    w: usize,
    out_w: usize,
    x: usize,
}

/// A frame's planes: Y, U, V, and A if it has one.
type Planes<'a> = (&'a [u8], &'a [u8], &'a [u8], Option<&'a [u8]>);

fn to_rgba(out: &mut [u8], b: Band, (ys, us, vs, al): Planes, m: [i32; 4]) {
    let clamp = |v: i32| ((v + 512) >> 10).clamp(0, 255) as u8;
    let w = b.w;
    for r in 0..b.rows {
        let row = b.first + r;
        let o = &mut out[(r * b.out_w + b.x) * 4..][..w * 4];
        let y = &ys[row * w..][..w];
        let (u, v) = (&us[row / 2 * (w / 2)..][..w / 2], &vs[row / 2 * (w / 2)..][..w / 2]);
        let a = al.map(|a| &a[row * w..][..w]);
        for (x, (o, &y)) in o.as_chunks_mut::<4>().0.iter_mut().zip(y).enumerate() {
            let (cu, cv) = (u[x / 2] as i32 - 128, v[x / 2] as i32 - 128);
            let l = 1192 * (y as i32 - 16);
            *o = [clamp(l + m[0] * cv), clamp(l - m[1] * cu - m[2] * cv), clamp(l + m[3] * cu), a.map_or(255, |a| a[x])];
        }
    }
}
