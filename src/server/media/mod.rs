pub mod ffmpeg;
pub mod keyframes;
pub mod mp4;
pub mod render;
pub mod sheet;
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

/// What's over a day old in a folder of files that are in use for a while only.
pub fn delete_old_files(dir: &std::path::Path) {
    let day = std::time::Duration::from_secs(24 * 3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|a| a > day)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}
