//! Recognising video files and reading their size and length from the
//! container's headers (MP4/MOV), without decoding anything.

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
    None
}

/// Size and length of a video file. None if it can't be read (or isn't complete yet).
pub fn video_info(path: &Path) -> Option<VideoInfo> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let info = mp4(&mut f, len)?;
    (info.width > 0 && info.height > 0).then_some(info)
}

/// Headers larger than this aren't worth reading (real ones are far smaller).
const MAX_HEADER: u64 = 64 * 1024 * 1024;

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |n, x| (n << 8) | *x as u64)
}

// ---------- MP4 / MOV ----------

/// The boxes directly inside `b`: (type, contents).
pub(crate) fn boxes(mut b: &[u8]) -> Vec<([u8; 4], &[u8])> {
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
pub(crate) fn video_track(trak: &[u8]) -> Option<(u32, u32)> {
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
