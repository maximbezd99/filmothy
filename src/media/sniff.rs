//! What a file is, from its first bytes or its name.

use std::path::Path;

/// Detect the image format from its first bytes; returns a file extension.
pub fn sniff_image(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        Some("gif")
    } else if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("webp")
    } else if b.len() > 12 && &b[4..8] == b"ftyp" && (&b[8..12] == b"avif" || &b[8..12] == b"avis") {
        Some("avif")
    } else if b.len() > 26 && b.starts_with(b"BM") {
        Some("bmp")
    } else if b.len() > 6 && b.starts_with(&[0, 0, 1, 0]) {
        Some("ico")
    } else {
        let head = String::from_utf8_lossy(&b[..b.len().min(2048)]).to_lowercase();
        (head.trim_start().starts_with('<') && head.contains("<svg")).then_some("svg")
    }
}

/// Detect a video from its first bytes; returns a file extension.
pub fn sniff_video(b: &[u8]) -> Option<&'static str> {
    if b.len() > 12 && &b[4..8] == b"ftyp" {
        return match &b[8..12] {
            // still images in the same container
            b"avif" | b"avis" | b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"msf1" => None,
            b"M4A " | b"M4B " => None, // audio only
            b"qt  " => Some("mov"),
            _ => Some("mp4"),
        };
    }
    None
}

/// Detect a sound from its first bytes; returns a file extension.
pub fn sniff_audio(b: &[u8]) -> Option<&'static str> {
    if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" {
        Some("wav")
    } else if b.starts_with(b"ID3") || (b.len() > 2 && b[0] == 0xFF && b[1] & 0xE0 == 0xE0 && b[1] & 0x06 != 0) {
        // (an MPEG audio frame: layer bits not 00; AAC's ADTS has them 00)
        Some("mp3")
    } else if b.len() > 2 && b[0] == 0xFF && b[1] & 0xF6 == 0xF0 {
        Some("aac")
    } else if b.len() > 12 && &b[4..8] == b"ftyp" && (&b[8..12] == b"M4A " || &b[8..12] == b"M4B ") {
        Some("m4a")
    } else if b.starts_with(b"OggS") {
        Some(if b.windows(8).take(80).any(|w| w == b"OpusHead") { "opus" } else { "ogg" })
    } else if b.starts_with(b"fLaC") {
        Some("flac")
    } else {
        None
    }
}

/// A file's extension, in lower case.
pub fn ext_of(p: &Path) -> Option<String> {
    p.extension().map(|e| e.to_string_lossy().to_lowercase())
}

pub fn has_ext(p: &Path, exts: &[&str]) -> bool {
    ext_of(p).is_some_and(|e| exts.contains(&e.as_str()))
}

pub fn mime_for(path: &Path) -> &'static str {
    match ext_of(path).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        Some("svg") => "image/svg+xml",
        // (.mov too: browsers play it when it's called MP4)
        Some("mp4" | "m4v" | "mov") => "video/mp4",
        Some("md" | "txt") => "text/plain; charset=utf-8",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("ogg" | "oga") => "audio/ogg",
        Some("opus") => "audio/ogg; codecs=opus",
        Some("flac") => "audio/flac",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}
