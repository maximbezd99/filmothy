//! A map with a quick hash (FxHash) for what's looked up by the thousand: the
//! board's files and ids, short strings, on every look through the folder.

use std::{collections::HashMap, hash::BuildHasherDefault};

pub type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

#[derive(Default)]
pub struct Fx(u64);

impl std::hash::Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        let mut add = |w: u64| self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
        let (words, rest) = bytes.as_chunks::<8>();
        for w in words {
            add(u64::from_le_bytes(*w));
        }
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            add(u64::from_le_bytes(last));
        }
    }

    fn write_u8(&mut self, b: u8) {
        self.write(&[b]);
    }

    fn finish(&self) -> u64 {
        self.0
    }
}
