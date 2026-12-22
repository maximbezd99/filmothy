//! What's kept to be used again (pictures and title cards as drawn, frames as looked at):
//! the most lately used, up to a number of them and of bytes in all.

use std::sync::{Arc, Mutex};

pub struct Kept<V> {
    /// Least lately used first.
    all: Mutex<Vec<(String, Arc<V>, usize)>>,
    most: usize,
    bytes: usize,
}

impl<V> Kept<V> {
    pub fn new(most: usize, bytes: usize) -> Kept<V> {
        Kept { all: Mutex::default(), most, bytes }
    }

    pub fn get(&self, key: &str) -> Option<Arc<V>> {
        let mut all = self.all.lock().unwrap();
        let i = all.iter().position(|(k, ..)| k == key)?;
        let hit = all.remove(i);
        let v = hit.1.clone();
        all.push(hit);
        Some(v)
    }

    /// Keep `v` (`size` bytes) as `key`, letting go of the least lately used beyond the bounds.
    pub fn put(&self, key: String, v: Arc<V>, size: usize) {
        let mut all = self.all.lock().unwrap();
        all.retain(|(k, ..)| *k != key);
        all.push((key, v, size));
        while all.len() > self.most || all.len() > 1 && all.iter().map(|e| e.2).sum::<usize>() > self.bytes {
            all.remove(0);
        }
    }

    /// The one kept as `key`, or else made now and kept.
    pub fn get_or(&self, key: String, make: impl FnOnce() -> Result<V, String>, size: impl Fn(&V) -> usize) -> Result<Arc<V>, String> {
        if let Some(v) = self.get(&key) {
            return Ok(v);
        }
        let v = Arc::new(make()?);
        self.put(key, v.clone(), size(&v));
        Ok(v)
    }
}
