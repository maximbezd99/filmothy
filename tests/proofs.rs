//! Proofs for every input of the sizes given, by the Kani model checker: `cargo kani --tests`.

#![cfg(kani)]

use moodboard::http::byte_range;
use moodboard::media::{keyframes::shrink, mp4::boxes, sniff::sniff_video};

/// Found: `from + MAX_PART` could go past `u64::MAX`.
#[kani::proof]
fn byte_ranges_stay_in_the_file() {
    let (from, to, len): (Option<u64>, Option<u64>, u64) = (kani::any(), kani::any(), kani::any());
    if let Some(Some((a, b))) = byte_range(from, to, len) {
        assert!(a <= b && b < len);
        assert!(b - a < 4 * 1024 * 1024);
        if let Some(f) = from {
            assert!(a == f);
        }
    }
    if from.is_some_and(|f| f >= len) {
        assert!(byte_range(from, to, len) == Some(None));
    }
}

/// A box has a header of at least 8 bytes.
#[kani::proof]
#[kani::unwind(10)]
fn mp4_boxes_from_any_bytes() {
    let bytes: [u8; 24] = kani::any();
    let n: usize = kani::any_where(|n| *n <= 24);
    let b = &bytes[..n];
    let found = boxes(b);
    assert!(found.len() <= n / 8);
    let start = b.as_ptr() as usize;
    for (_, c) in &found {
        let at = c.as_ptr() as usize;
        assert!(at >= start + 8 && at + c.len() <= start + n);
    }
}

/// Kani needs fixed sizes, so there's a proof for each.
fn shrinks(w: usize, h: usize, tw: usize, th: usize) {
    let pixels: [u8; 12] = kani::any();
    let p = &pixels[..w * h];
    let out = shrink(p, w, h, tw, th);
    assert!(out.len() == tw * th);
    let (lo, hi) = (*p.iter().min().unwrap(), *p.iter().max().unwrap());
    for v in out {
        assert!(v >= lo && v <= hi);
    }
}

#[kani::proof]
#[kani::unwind(13)]
fn shrinking_a_frame_to_a_coarser_grid() {
    shrinks(4, 3, 2, 2);
}

#[kani::proof]
#[kani::unwind(13)]
fn shrinking_a_frame_to_a_finer_grid() {
    shrinks(2, 3, 3, 4);
}

#[kani::proof]
#[kani::unwind(13)]
fn shrinking_a_frame_unevenly() {
    shrinks(3, 4, 2, 3);
}

#[kani::proof]
#[kani::unwind(17)]
fn sniffing_any_bytes() {
    let bytes: [u8; 16] = kani::any();
    let n: usize = if kani::any() { 16 } else { 12 };
    if let Some(ext) = sniff_video(&bytes[..n]) {
        assert!(ext == "mp4" || ext == "mov");
        assert!(&bytes[4..8] == b"ftyp");
    }
}
