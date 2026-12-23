pub mod ffmpeg;
pub mod keyframes;
pub mod mp4;
pub mod render;
pub mod sniff;
pub mod thumbs;

/// FNV-1a: must stay the same across runs and builds, as it names files.
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
