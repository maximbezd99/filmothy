//! Decoding an H.264 track of an MP4 or MOV file, frame by frame.

use super::measure::Yuv;
use image::{RgbImage, imageops};
use std::{fs::File, io::BufReader, path::Path};

/// An H.264 track in an MP4 or MOV file.
pub struct Source {
    mp4: mp4::Mp4Reader<BufReader<File>>,
    track: u32,
    samples: u32,
    timescale: f64,
    /// SPS and PPS, as Annex B.
    params: Vec<u8>,
    length_size: usize,
}

pub fn open(path: &Path) -> Result<Source, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mp4 = mp4::Mp4Reader::read_header(BufReader::new(f), size).map_err(|_| "not an MP4 or MOV file".to_string())?;
    let (track, t) = mp4.tracks().iter().find(|(_, t)| t.media_type().ok() == Some(mp4::MediaType::H264))
        .map(|(id, t)| (*id, t)).ok_or("no H.264 video in it")?;
    let mut params = vec![];
    for ps in [t.sequence_parameter_set(), t.picture_parameter_set()] {
        params.extend_from_slice(&[0, 0, 0, 1]);
        params.extend_from_slice(ps.map_err(|_| "no H.264 parameters")?);
    }
    let length_size = t.trak.mdia.minf.stbl.stsd.avc1.as_ref().map_or(4, |a| (a.avcc.length_size_minus_one & 3) as usize + 1);
    let samples = t.sample_count();
    let timescale = t.timescale().max(1) as f64;
    Ok(Source { mp4, track, samples, timescale, params, length_size })
}

/// Decode every frame, in file order: `each(sample, time, frame)`; it returns
/// false to stop. -> how many frames were decoded.
pub fn decode(src: &mut Source, mut each: impl FnMut(u32, f64, &Yuv) -> bool) -> usize {
    let mut dec = rusty_h264_decoder::Decoder::new();
    let mut done = 0;
    for s in 1..=src.samples {
        let Ok(Some(sample)) = src.mp4.read_sample(src.track, s) else { continue };
        let t = (sample.start_time as i64 + sample.rendering_offset as i64) as f64 / src.timescale;
        let mut au = if s == 1 || sample.is_sync { src.params.clone() } else { vec![] };
        let (b, ls) = (&sample.bytes[..], src.length_size);
        let mut i = 0;
        while i + ls <= b.len() {
            let len = b[i..i + ls].iter().fold(0usize, |n, &x| (n << 8) | x as usize);
            let end = (i + ls + len).min(b.len());
            au.extend_from_slice(&[0, 0, 0, 1]);
            au.extend_from_slice(&b[i + ls..end]);
            i = end;
        }
        if let Ok(Some(p)) = dec.decode(&au) {
            done += 1;
            let (w, h) = (p.width, p.height);
            if p.y.len() < w * h || p.u.len() < (w / 2) * (h / 2) || p.v.len() < (w / 2) * (h / 2) || w < 16 || h < 16 {
                continue;
            }
            if !each(s, t, &Yuv { w, h, y: &p.y, u: &p.u, v: &p.v }) {
                break;
            }
        }
    }
    done
}

/// The picture as RGB, at most `max_edge` pixels wide or high (BT.709, as
/// cameras and generators tag their videos; limited range).
pub fn to_rgb(f: &Yuv, max_edge: u32) -> RgbImage {
    let (w, h) = (f.w, f.h);
    let cw = w / 2;
    let mut img = RgbImage::new(w as u32, h as u32);
    for (y, row) in img.rows_mut().enumerate() {
        for (x, px) in row.enumerate() {
            let c = (y / 2).min(h / 2 - 1) * cw + (x / 2).min(cw - 1);
            let l = 1.164 * (f.y[y * w + x] as f32 - 16.0);
            let (u, v) = (f.u[c] as f32 - 128.0, f.v[c] as f32 - 128.0);
            let px_ = [l + 1.793 * v, l - 0.213 * u - 0.533 * v, l + 2.112 * u];
            px.0 = px_.map(|c| c.round().clamp(0.0, 255.0) as u8);
        }
    }
    let k = (max_edge as f64 / w.max(h) as f64).min(1.0);
    if k < 1.0 {
        img = imageops::resize(&img, (w as f64 * k).round() as u32, (h as f64 * k).round() as u32, imageops::FilterType::Triangle);
    }
    img
}

