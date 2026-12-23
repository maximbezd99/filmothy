//! A board's vectors, kept in its folder so that nothing is sent twice.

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

/// All in memory: 100,000 vectors take 150 MB.
pub struct Store {
    pub root: PathBuf,
    pub at: HashMap<String, usize>,
    vecs: Vec<f16>,
}

impl Store {
    pub fn path(root: &Path) -> PathBuf {
        root.join(DIR).join(STORE)
    }

    pub fn load(root: &Path) -> Store {
        let mut s = Store { root: root.to_path_buf(), at: HashMap::new(), vecs: vec![] };
        let Ok(bytes) = fs::read(Self::path(root)) else { return s };
        if bytes.len() < MAGIC.len() + 2 || &bytes[..MAGIC.len()] != MAGIC || u16::from_le_bytes([bytes[6], bytes[7]]) as usize != DIMS {
            eprintln!("Search: {} isn't a store of {DIMS}-number vectors; starting over", Self::path(root).display());
            // What's added would follow what can't be read.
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
            let v = bytes[p + 2 + n..end].as_chunks::<2>().0.iter().map(|b| f16::from_le_bytes(*b));
            s.put(key, v);
            p = end;
        }
        if p < bytes.len() {
            // The app stopped while writing one: anything added after it couldn't be read.
            if let Err(e) = fs::OpenOptions::new().write(true).open(Self::path(root)).and_then(|f| f.set_len(p as u64)) {
                eprintln!("The search store couldn't be cut back to its last whole vector: {e}");
            }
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

    pub fn add(&mut self, key: &str, v: &[f32]) -> io::Result<()> {
        let path = Self::path(&self.root);
        // Not `create_dir_all`: a board deleted meanwhile isn't made again.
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

    /// Cosine: both vectors are of length 1.
    pub fn score(&self, key: &str, q: &[f32]) -> Option<f32> {
        let i = *self.at.get(key)?;
        Some(self.vecs[i * DIMS..(i + 1) * DIMS].iter().zip(q).map(|(a, b)| a.to_f32() * b).sum())
    }
}
