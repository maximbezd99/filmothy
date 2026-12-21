//! Smaller copies of board images, so a board full of large pictures loads
//! fast (especially on phones). The browser asks for `/files/<path>?w=<px>`;
//! we serve a copy at the next size up from a few fixed widths, made once and
//! kept in the board's hidden `.thumbs/` folder. Originals are never changed.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use tokio::sync::Semaphore;

/// The widths copies are made at. Anything wider than the largest is served as the original.
pub const WIDTHS: [u32; 3] = [480, 960, 1920];
const DIR: &str = ".thumbs";

/// Resizing is CPU-heavy: a few at a time.
static WORKERS: LazyLock<Semaphore> =
    LazyLock::new(|| Semaphore::new(std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 6))));

/// The file to serve for `original` shown about `want` px wide: a cached
/// smaller copy, or the original when no smaller copy makes sense.
pub async fn for_width(root: &Path, original: &Path, want: u32) -> PathBuf {
    match copy_for(root, original, want).await {
        Some(p) => p,
        None => original.to_path_buf(),
    }
}

async fn copy_for(root: &Path, original: &Path, want: u32) -> Option<PathBuf> {
    let width = *WIDTHS.iter().find(|w| **w >= want)?;
    let ext = original.extension()?.to_str()?.to_ascii_lowercase();
    // GIFs may be animated, SVGs are already small and sharp; others we can't decode.
    if !matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "bmp") {
        return None;
    }
    let size = imagesize::size(original).ok()?;
    if size.width as u32 <= width {
        return None;
    }
    let meta = std::fs::metadata(original).ok()?;
    let stamp = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    let rel = original.strip_prefix(root).ok()?.to_string_lossy().into_owned();
    let key = hash_bytes(format!("{rel}|{}|{stamp}", meta.len()).as_bytes());
    let dir = root.join(DIR).join(width.to_string());
    // The format is decided when the copy is made (JPEG, or PNG if it has transparency).
    for e in ["jpg", "png"] {
        let p = dir.join(format!("{key:016x}.{e}"));
        if p.is_file() {
            return Some(p);
        }
    }
    let _permit = WORKERS.acquire().await.ok()?;
    let (src, dir2) = (original.to_path_buf(), dir.clone());
    tokio::task::spawn_blocking(move || make(&src, &dir2, key, width)).await.ok()?
}

fn make(src: &Path, dir: &Path, key: u64, width: u32) -> Option<PathBuf> {
    let img = image::ImageReader::open(src).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let height = ((img.height() as f64) * (width as f64) / (img.width() as f64)).round().max(1.0) as u32;
    let small = img.resize_exact(width, height, image::imageops::FilterType::Triangle);
    std::fs::create_dir_all(dir).ok()?;
    let (bytes, ext) = encode(&small, 84)?;
    let dest = dir.join(format!("{key:016x}.{ext}"));
    let tmp = dir.join(format!(".{key:016x}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes).ok()?;
    std::fs::rename(&tmp, &dest).ok()?;
    Some(dest)
}

/// An image (as bytes) made to fit within `max_edge` px on its longer side:
/// returns the new bytes and their extension, or None when it already fits or
/// can't be decoded (then use the original as it is). Blocking: call from
/// `spawn_blocking`.
pub fn shrink_bytes(bytes: &[u8], max_edge: u32) -> Option<(Vec<u8>, &'static str)> {
    let size = imagesize::blob_size(bytes).ok()?;
    if (size.width.max(size.height) as u32) <= max_edge {
        return None;
    }
    let img = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.decode().ok()?;
    encode(&img.resize(max_edge, max_edge, image::imageops::FilterType::Triangle), 90)
}

/// A picture as a JPEG of `quality`, or a PNG if it has transparency.
fn encode(img: &image::DynamicImage, quality: u8) -> Option<(Vec<u8>, &'static str)> {
    if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255) {
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
        return Some((out.into_inner(), "png"));
    }
    let mut out = Vec::new();
    img.to_rgb8().write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)).ok()?;
    Some((out, "jpg"))
}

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
