//! The vectors of a board, kept in its folder (`.search/`): one file per
//! model, added to as new things come, so nothing is sent twice.

use crate::openrouter::embed::DIMS;
use half::f16;
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub const DIR: &str = ".search";
const STORE: &str = "gemini-embedding-2-768.vec";
const MAGIC: &[u8; 6] = b"MBVEC\x01";


/// The vectors of one board, all in memory (768 half-precision numbers each:
/// 1.5 KB, so 100,000 of them take 150 MB).
pub struct Store {
    pub root: PathBuf,
    pub at: HashMap<String, usize>,
    vecs: Vec<f16>,
}

impl Store {
    pub fn path(root: &Path) -> PathBuf {
        root.join(DIR).join(STORE)
    }

    /// Read the board's vectors (none yet: an empty store). A record cut short
    /// (the app stopped while writing it) is left out.
    pub fn load(root: &Path) -> Store {
        let mut s = Store { root: root.to_path_buf(), at: HashMap::new(), vecs: vec![] };
        let Ok(bytes) = fs::read(Self::path(root)) else { return s };
        if bytes.len() < MAGIC.len() + 2 || &bytes[..MAGIC.len()] != MAGIC || u16::from_le_bytes([bytes[6], bytes[7]]) as usize != DIMS {
            eprintln!("Search: {} isn't a store of {DIMS}-number vectors; starting over", Self::path(root).display());
            // (else what's added would follow what can't be read)
            let _ = fs::remove_file(Self::path(root));
            return s;
        }
        let mut p = MAGIC.len() + 2;
        while p + 2 <= bytes.len() {
            let n = u16::from_le_bytes([bytes[p], bytes[p + 1]]) as usize;
            let end = p + 2 + n + DIMS * 2;
            if end > bytes.len() {
                break;
            }
            let key = String::from_utf8_lossy(&bytes[p + 2..p + 2 + n]).into_owned();
            let v = bytes[p + 2 + n..end].chunks_exact(2).map(|b| f16::from_le_bytes([b[0], b[1]]));
            s.put(key, v);
            p = end;
        }
        if p < bytes.len() {
            // A vector cut short (the app stopped while writing it): what's
            // added goes where it began, or nothing after it could be read.
            let _ = fs::OpenOptions::new().write(true).open(Self::path(root)).and_then(|f| f.set_len(p as u64));
        }
        s
    }

    fn put(&mut self, key: String, v: impl Iterator<Item = f16>) {
        match self.at.get(&key) {
            Some(&i) => self.vecs.splice(i * DIMS..(i + 1) * DIMS, v).for_each(drop),
            None => {
                self.at.insert(key, self.vecs.len() / DIMS);
                self.vecs.extend(v);
            }
        }
    }

    /// Keep a vector, on disk too.
    pub fn add(&mut self, key: &str, v: &[f32]) -> io::Result<()> {
        let path = Self::path(&self.root);
        // (only inside the board's folder: one deleted meanwhile isn't made again)
        match fs::create_dir(path.parent().unwrap()) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let new = !path.exists();
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&path)?;
        let mut rec = Vec::with_capacity(8 + 2 + key.len() + DIMS * 2);
        if new {
            rec.extend_from_slice(MAGIC);
            rec.extend_from_slice(&(DIMS as u16).to_le_bytes());
        }
        rec.extend_from_slice(&(key.len() as u16).to_le_bytes());
        rec.extend_from_slice(key.as_bytes());
        let half: Vec<f16> = v.iter().map(|&x| f16::from_f32(x)).collect();
        for x in &half {
            rec.extend_from_slice(&x.to_le_bytes());
        }
        f.write_all(&rec)?;
        self.put(key.to_string(), half.into_iter());
        Ok(())
    }

    /// How close a kept vector is to `q` (cosine: both are of length 1).
    pub fn score(&self, key: &str, q: &[f32]) -> Option<f32> {
        let i = *self.at.get(key)?;
        Some(self.vecs[i * DIMS..(i + 1) * DIMS].iter().zip(q).map(|(a, b)| a.to_f32() * b).sum())
    }
}
