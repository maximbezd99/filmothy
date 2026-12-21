//! Names and paths of a board's files.

use std::path::{Path, PathBuf};

pub(super) fn hidden(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// Turn arbitrary text into a safe, readable file stem.
pub fn sanitize(s: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(50).collect();
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { fallback.to_string() } else { out }
}

/// `<stem>.<ext>` in `dir`, or `<stem>-2.<ext>`… if that's taken.
pub(super) fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    p
}

/// A file's path relative to the board, given where it is in it.
pub(super) fn relative(dir: &str, path: &Path) -> String {
    format!("{dir}/{}", path.file_name().unwrap_or_default().to_string_lossy())
}

/// Path for showing to the user (strips Windows' `\\?\` verbatim prefix).
pub fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").map(str::to_string).unwrap_or_else(|| s.into_owned())
}

/// Resolve `rel` inside `root`, refusing anything that escapes it.
pub fn resolve_in(root: &Path, rel: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let p = root.join(rel).canonicalize().ok()?;
    (p.starts_with(&root) && p.is_file()).then_some(p)
}

/// The folder (relative to the board) of a video file's keyframes.
pub fn frames_folder(video: &str) -> String {
    let stem = Path::new(video).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{}/{}-{:08x}", super::FRAMES_DIR, sanitize(&stem, "video"), crate::media::hash_bytes(video.as_bytes()) as u32)
}
