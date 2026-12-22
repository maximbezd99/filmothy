//! Between RGB and YUV, which video is made of: limited range, with BT.709's colours
//! (a source in BT.601's, as one that says so or is small and says nothing is taken
//! by browsers, is moved into BT.709's as it's read).

/// Y of an RGB colour.
pub fn luma(r: u8, g: u8, b: u8) -> u8 {
    (((47 * r as i32 + 157 * g as i32 + 16 * b as i32 + 128) >> 8) + 16) as u8
}

/// U and V of an RGB colour.
pub fn chroma(r: u8, g: u8, b: u8) -> (u8, u8) {
    let (r, g, b) = (r as i32, g as i32, b as i32);
    ((((-26 * r - 87 * g + 112 * b + 128) >> 8) + 128) as u8, (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128) as u8)
}

/// A YUV 4:2:0 frame `w`×`h` in BT.601's colours (planes Y, U, V, then whatever else),
/// moved into BT.709's, in place.
pub fn bt601_to_709(px: &mut [u8], (w, h): (usize, usize)) {
    let (cw, ch) = (w / 2, h / 2);
    let (ys, uv) = px.split_at_mut(w * h);
    let (us, rest) = uv.split_at_mut(cw * ch);
    let vs = &mut rest[..cw * ch];
    let clamp = |v: i32| v.clamp(0, 255) as u8;
    for (k, (u, v)) in us.iter_mut().zip(vs.iter_mut()).enumerate() {
        let (cu, cv) = (*u as i32 - 128, *v as i32 - 128);
        // (×1024: what U and V add to Y, and to each other)
        let dy = (-118 * cu - 213 * cv + 512) >> 10;
        *u = clamp(128 + ((1043 * cu + 117 * cv + 512) >> 10));
        *v = clamp(128 + ((77 * cu + 1050 * cv + 512) >> 10));
        let (x, y) = (2 * (k % cw), 2 * (k / cw));
        for i in [y * w + x, y * w + x + 1, (y + 1) * w + x, (y + 1) * w + x + 1] {
            ys[i] = clamp(ys[i] as i32 + dy);
        }
    }
}

/// A YUV 4:2:0 frame `w`×`h` (both even; BT.709) as RGBA, into `out`.
pub fn yuv420_to_rgba(src: &[u8], (w, h): (usize, usize), out: &mut [u8]) {
    let (cw, ch) = (w / 2, h / 2);
    let (ys, rest) = src.split_at(w * h);
    let (us, vs) = rest.split_at(cw * ch);
    let clamp = |v: i32| ((v + 512) >> 10).clamp(0, 255) as u8;
    for (row, o) in out.chunks_exact_mut(w * 4).take(h).enumerate() {
        let y = &ys[row * w..][..w];
        let (u, v) = (&us[row / 2 * cw..][..cw], &vs[row / 2 * cw..][..cw]);
        for (x, (o, &y)) in o.as_chunks_mut::<4>().0.iter_mut().zip(y).enumerate() {
            // (×1024: red from V; green from U and V; blue from U)
            let (cu, cv) = (u[x / 2] as i32 - 128, v[x / 2] as i32 - 128);
            let l = 1192 * (y as i32 - 16);
            *o = [clamp(l + 1836 * cv), clamp(l - 218 * cu - 546 * cv), clamp(l + 2163 * cu), 255];
        }
    }
}
