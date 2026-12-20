//! Recognising video files and reading their size and length from the
//! container's headers (MP4/MOV and WebM), without decoding anything.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Default, Debug, Clone, Copy, PartialEq)]
pub struct VideoInfo {
    /// Displayed size in pixels (rotation applied).
    pub width: u32,
    pub height: u32,
    /// Length in seconds.
    pub seconds: Option<f64>,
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
    // Matroska is the same container, but browsers only promise WebM.
    let head = &b[..b.len().min(64)];
    (b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) && head.windows(4).any(|w| w == b"webm")).then_some("webm")
}

/// Size and length of a video file. None if it can't be read (or isn't complete yet).
pub fn video_info(path: &Path) -> Option<VideoInfo> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).ok()?;
    let info = if magic == [0x1A, 0x45, 0xDF, 0xA3] { webm(&mut f, len) } else { mp4(&mut f, len) }?;
    (info.width > 0 && info.height > 0).then_some(info)
}

/// Headers larger than this aren't worth reading (real ones are far smaller).
const MAX_HEADER: u64 = 64 * 1024 * 1024;

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, x| (n << 8) | *x as u64)
}

// ---------- MP4 / MOV ----------

/// The boxes directly inside `b`: (type, contents).
fn boxes(mut b: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = vec![];
    while b.len() >= 8 {
        let kind = [b[4], b[5], b[6], b[7]];
        let (head, size) = match be(&b[..4]) {
            0 => (8, b.len() as u64),
            1 if b.len() >= 16 => (16, be(&b[8..16])),
            n => (8, n),
        };
        if size < head as u64 || size > b.len() as u64 {
            break;
        }
        out.push((kind, &b[head..size as usize]));
        b = &b[size as usize..];
    }
    out
}

fn mp4(f: &mut File, len: u64) -> Option<VideoInfo> {
    // Walk the top-level boxes to `moov` (it may come after all the video data).
    let mut at = 0u64;
    let moov = loop {
        if at + 8 > len {
            return None;
        }
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8]).ok()?;
        let (head, size) = match be(&h[..4]) {
            0 => (8, len - at),
            1 => {
                f.read_exact(&mut h[8..16]).ok()?;
                (16, be(&h[8..16]))
            }
            n => (8, n),
        };
        if size < head || at.checked_add(size)? > len {
            return None;
        }
        if &h[4..8] == b"moov" {
            if size > MAX_HEADER {
                return None;
            }
            let mut body = vec![0; (size - head) as usize];
            f.read_exact(&mut body).ok()?;
            break body;
        }
        at += size;
    };

    let mut info = VideoInfo::default();
    for (kind, b) in boxes(&moov) {
        match &kind {
            b"mvhd" => {
                let (scale, dur) = match b.first()? {
                    1 => (b.get(20..24)?, b.get(24..32)?),
                    _ => (b.get(12..16)?, b.get(16..20)?),
                };
                if be(scale) > 0 && be(dur) > 0 {
                    info.seconds = Some(be(dur) as f64 / be(scale) as f64);
                }
            }
            b"trak" if info.width == 0 => {
                if let Some((w, h)) = video_track(b) {
                    (info.width, info.height) = (w, h);
                }
            }
            _ => {}
        }
    }
    Some(info)
}

/// The displayed size of a track, if it's a video track.
fn video_track(trak: &[u8]) -> Option<(u32, u32)> {
    let find = |b: &[u8], k: &[u8; 4]| boxes(b).into_iter().find(|(t, _)| t == k).map(|(_, c)| c.to_vec());
    let hdlr = find(&find(trak, b"mdia")?, b"hdlr")?;
    if hdlr.get(8..12)? != b"vide" {
        return None;
    }
    let tkhd = find(trak, b"tkhd")?;
    let m = if tkhd.first()? == &1 { 52 } else { 40 }; // the rotation matrix, then width and height (16.16)
    let w = be(tkhd.get(m + 36..m + 40)?) as u32 >> 16;
    let h = be(tkhd.get(m + 40..m + 44)?) as u32 >> 16;
    // Phones film sideways and store a quarter turn: a = 0 and b != 0.
    let turned = be(tkhd.get(m..m + 4)?) == 0 && be(tkhd.get(m + 4..m + 8)?) != 0;
    Some(if turned { (h, w) } else { (w, h) })
}

// ---------- WebM ----------

/// One EBML element's header at the start of `b`: (id, size of its contents, header length).
/// The size is None when the file leaves it open ("unknown", as live recordings do).
fn ebml(b: &[u8]) -> Option<(u64, Option<u64>, usize)> {
    let id_len = b.first()?.leading_zeros() as usize + 1;
    if id_len > 4 {
        return None;
    }
    let id = be(b.get(..id_len)?);
    let size_len = b.get(id_len)?.leading_zeros() as usize + 1;
    if size_len > 8 {
        return None;
    }
    let raw = be(b.get(id_len..id_len + size_len)?);
    let mask = (1u64 << (7 * size_len)) - 1;
    let size = raw & mask;
    Some((id, (size != mask).then_some(size), id_len + size_len))
}

fn children(mut b: &[u8]) -> Vec<(u64, &[u8])> {
    let mut out = vec![];
    while let Some((id, size, head)) = ebml(b) {
        let end = size.map_or(b.len() as u64, |s| s.saturating_add(head as u64)).min(b.len() as u64) as usize;
        out.push((id, &b[head..end]));
        b = &b[end..];
    }
    out
}

fn webm(f: &mut File, len: u64) -> Option<VideoInfo> {
    // Info and Tracks come before the video data, near the start.
    f.seek(SeekFrom::Start(0)).ok()?;
    let mut head = vec![0; len.min(1024 * 1024) as usize];
    f.read_exact(&mut head).ok()?;
    let mut info = VideoInfo::default();
    let segment = children(&head).into_iter().find(|(id, _)| *id == 0x1853_8067)?.1;
    for (id, b) in children(segment) {
        match id {
            0x1549_A966 => {
                // Info: length, in units of TimestampScale nanoseconds
                let (mut scale, mut dur) = (1_000_000.0, None);
                for (id, v) in children(b) {
                    match (id, v.len()) {
                        (0x2A_D7B1, _) => scale = be(v) as f64,
                        (0x4489, 4) => dur = Some(f32::from_bits(be(v) as u32) as f64),
                        (0x4489, 8) => dur = Some(f64::from_bits(be(v))),
                        _ => {}
                    }
                }
                info.seconds = dur.map(|d| d * scale / 1e9).filter(|s| s.is_finite() && *s > 0.0);
            }
            0x1654_AE6B => {
                // Tracks > TrackEntry > Video > PixelWidth / PixelHeight
                let video = children(b).into_iter().filter(|(id, _)| *id == 0xAE)
                    .find_map(|(_, t)| children(t).into_iter().find(|(id, _)| *id == 0xE0));
                for (id, v) in video.map(|(_, v)| children(v)).unwrap_or_default() {
                    match id {
                        0xB0 => info.width = be(v) as u32,
                        0xBA => info.height = be(v) as u32,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Some(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend(kind);
        v.extend(body);
        v
    }

    fn sample(turned: bool) -> Vec<u8> {
        let mut mvhd = vec![0; 100];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&5500u32.to_be_bytes());
        let mut tkhd = vec![0; 84];
        tkhd[if turned { 44 } else { 40 }..][..4].copy_from_slice(&0x10000u32.to_be_bytes());
        tkhd[76..80].copy_from_slice(&(1280u32 << 16).to_be_bytes());
        tkhd[80..84].copy_from_slice(&(720u32 << 16).to_be_bytes());
        let mut hdlr = vec![0; 24];
        hdlr[8..12].copy_from_slice(b"vide");
        let trak = [bx(b"tkhd", &tkhd), bx(b"mdia", &bx(b"hdlr", &hdlr))].concat();
        let moov = [bx(b"mvhd", &mvhd), bx(b"trak", &trak)].concat();
        // the video data first, as many encoders write it
        [bx(b"ftyp", b"isom\0\0\0\0isom"), bx(b"mdat", &[7; 50]), bx(b"moov", &moov)].concat()
    }

    fn info(bytes: &[u8], name: &str) -> Option<VideoInfo> {
        let p = std::env::temp_dir().join(format!("moodboard-probe-{}-{name}", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        let i = video_info(&p);
        std::fs::remove_file(&p).unwrap();
        i
    }

    #[test]
    fn reads_mp4() {
        let v = sample(false);
        assert_eq!(sniff_video(&v), Some("mp4"));
        assert_eq!(info(&v, "a"), Some(VideoInfo { width: 1280, height: 720, seconds: Some(5.5) }));
        assert_eq!(info(&sample(true), "b").map(|i| (i.width, i.height)), Some((720, 1280)));
    }

    #[test]
    fn cut_short_is_none() {
        let v = sample(false);
        for n in 0..v.len() {
            assert_eq!(info(&v[..n], "c"), None, "{n} bytes");
        }
    }

    #[test]
    fn stills_are_not_videos() {
        assert_eq!(sniff_video(b"\0\0\0\x20ftypavif\0\0\0\0"), None);
        assert_eq!(sniff_video(b"\0\0\0\x20ftypheic\0\0\0\0"), None);
        assert_eq!(sniff_video(b"GIF89a.............."), None);
    }
}
