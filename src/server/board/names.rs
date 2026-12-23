use std::{fs, io, path::{Path, PathBuf}, thread, time::Duration};

/// Windows takes a file by one of these names, whatever its extension, for a device.
const DEVICES: &[&str] = &["con", "prn", "aux", "nul"];

pub(super) fn hidden(p: &Path) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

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
    match out {
        _ if out.is_empty() => fallback.to_string(),
        _ if is_device(&out) => format!("{fallback}-{out}"),
        _ => out,
    }
}

fn is_device(stem: &str) -> bool {
    let stem = stem.to_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    DEVICES.contains(&stem.as_str()) || port.is_some_and(|n| n.len() == 1 && n != "0" && n.as_bytes()[0].is_ascii_digit())
}

pub(super) fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{stem}-{n}.{ext}"));
        n += 1;
    }
    p
}

pub(super) fn relative(dir: &str, path: &Path) -> String {
    format!("{dir}/{}", path.file_name().unwrap_or_default().to_string_lossy())
}

/// Without the `\\?\` that Windows puts before it, which few programs understand.
pub fn real_path(p: &Path) -> io::Result<PathBuf> {
    let real = p.canonicalize()?;
    Ok(real.to_str().and_then(plain).unwrap_or(real))
}

/// One that's a link keeps its own name: a board is known by it.
pub fn real_folder(dir: &Path) -> io::Result<PathBuf> {
    match (dir.is_symlink(), dir.parent(), dir.file_name()) {
        (true, Some(parent), Some(name)) => Ok(real_path(parent)?.join(name)),
        _ => real_path(dir),
    }
}

pub fn plain(verbatim: &str) -> Option<PathBuf> {
    let path = verbatim.strip_prefix(r"\\?\")?;
    Some(path.strip_prefix(r"UNC\").map_or_else(|| path.into(), |share| format!(r"\\{share}").into()))
}

pub fn resolve_in(root: &Path, rel: &str) -> Option<PathBuf> {
    let root = real_path(root).ok()?;
    let p = real_path(&root.join(rel)).ok()?;
    (p.starts_with(&root) && p.is_file()).then_some(p)
}

/// Windows doesn't move what a program has open, nor a folder with something open in it.
pub(super) fn in_use(e: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    cfg!(windows) && matches!(e.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION))
}

/// What's in use is mostly let go of within a moment: it's waited for, a second at most.
pub fn move_to(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..20 {
        match fs::rename(from, to) {
            Err(e) if in_use(&e) => thread::sleep(Duration::from_millis(50)),
            done => return done,
        }
    }
    fs::rename(from, to)
}

pub fn frames_folder(video: &str) -> String {
    let stem = Path::new(video).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{}/{}-{:08x}", super::FRAMES_DIR, sanitize(&stem, "video"), crate::media::hash_bytes(video.as_bytes()) as u32)
}
