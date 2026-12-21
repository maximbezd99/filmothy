//! Image and video files, without boards: recognising them, reading their size
//! and length, making smaller copies, choosing a video's keyframes, and
//! rendering timelines (with ffmpeg).

pub mod ffmpeg;
pub mod keyframes;
pub mod mp4;
pub mod render;
pub mod sniff;
pub mod thumbs;

/// A small, stable hash (FNV-1a): for naming copies so identical files are
/// stored once, and cache file names.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
