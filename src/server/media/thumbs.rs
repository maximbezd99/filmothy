use super::hash_bytes;
use std::path::{Path, PathBuf};
use tokio::sync::Semaphore;

pub const WIDTHS: [u32; 3] = [480, 960, 1920];
const DIR: &str = ".thumbs";

pub fn workers() -> Semaphore {
    Semaphore::new(std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 6)))
}

pub async fn for_width(root: &Path, original: &Path, want: u32, workers: &Semaphore) -> PathBuf {
    match copy_for(root, original, want, workers).await {
        Some(p) => p,
        None => original.to_path_buf(),
    }
}

async fn copy_for(root: &Path, original: &Path, want: u32, workers: &Semaphore) -> Option<PathBuf> {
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
    let rel: Vec<_> = original.strip_prefix(root).ok()?.iter().map(|part| part.to_string_lossy()).collect();
    let key = key_of(&rel.join("/"), &std::fs::metadata(original).ok()?)?;
    let dir = root.join(DIR).join(width.to_string());
    if let Some(p) = names(key).map(|n| dir.join(n)).into_iter().find(|p| p.is_file()) {
        return Some(p);
    }
    let _permit = workers.acquire().await.ok()?;
    let (src, dir2) = (original.to_path_buf(), dir.clone());
    tokio::task::spawn_blocking(move || make(&src, &dir2, key, width)).await.ok()?
}

/// Of one version of the file at `rel`.
fn key_of(rel: &str, meta: &std::fs::Metadata) -> Option<u64> {
    let stamp = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(hash_bytes(format!("{rel}|{}|{stamp}", meta.len()).as_bytes()))
}

fn names(key: u64) -> [String; 2] {
    ["jpg", "png"].map(|e| format!("{key:016x}.{e}"))
}

/// Before a file is erased: removes its copies, made while it was at any of `rels`.
pub fn forget(root: &Path, original: &Path, rels: &[&str]) {
    let Ok(meta) = std::fs::metadata(original) else { return };
    for key in rels.iter().filter_map(|rel| key_of(rel, &meta)) {
        for width in WIDTHS {
            for name in names(key) {
                let _ = std::fs::remove_file(root.join(DIR).join(width.to_string()).join(name));
            }
        }
    }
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

/// None: it already fits, or can't be decoded.
pub fn shrink_bytes(bytes: &[u8], max_edge: u32) -> Option<(Vec<u8>, &'static str)> {
    let size = imagesize::blob_size(bytes).ok()?;
    if (size.width.max(size.height) as u32) <= max_edge {
        return None;
    }
    let img = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.decode().ok()?;
    encode(&img.resize(max_edge, max_edge, image::imageops::FilterType::Triangle), 90)
}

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
