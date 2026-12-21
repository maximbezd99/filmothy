//! Proofs, checked by the Kani model checker for every input there is (within
//! the sizes given): `cargo kani --tests`. What each proves is in its name and
//! doc. (Only Kani builds this file: `cargo test` leaves it out.)

#![cfg(kani)]

use moodboard::http::byte_range;
use moodboard::media::{keyframes::shrink, mp4::boxes, sniff::sniff_video};

/// A range of a file asked for by a browser or player (`Range: bytes=a-b`):
/// whatever the numbers and the file's length, the answer is inside the file,
/// first byte before last, never more than a part at a time, and working it
/// out can't overflow. (It could: `from + MAX_PART` past `u64::MAX`.)
#[kani::proof]
fn byte_ranges_stay_in_the_file() {
    let (from, to, len): (Option<u64>, Option<u64>, u64) = (kani::any(), kani::any(), kani::any());
    if let Some(Some((a, b))) = byte_range(from, to, len) {
        assert!(a <= b && b < len);
        assert!(b - a < 4 * 1024 * 1024);
        // (and it's what was asked for, as far as it goes)
        if let Some(f) = from {
            assert!(a == f);
        }
    }
    // Something past the end, or nothing at all from the end: refused.
    if from.is_some_and(|f| f >= len) {
        assert!(byte_range(from, to, len) == Some(None));
    }
}

/// The boxes of an MP4 file, read from any bytes at all: no panic, each one's
/// contents inside what was read, and never more boxes than 8-byte headers fit.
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

/// Making a picture smaller for comparing frames: whatever is in the
/// picture, no index out of bounds or division by zero, and each cell lies
/// between the darkest and brightest of its pixels. (Sizes are fixed per
/// proof, as Kani needs; they include a grid finer than the picture.)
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

/// Recognising a video from its first bytes never fails on any bytes.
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
