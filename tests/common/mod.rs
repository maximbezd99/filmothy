//! What the Rust tests share: folders that clean up after themselves, large
//! boards, and a board kept as the app keeps it.

#![allow(dead_code)]

use moodboard::app::views::Views;
use moodboard::board::{Board, Changes, ItemPatch};

/// A board of `n` items in a new folder: 55% images, 35% texts, 10% videos
/// (without keyframes), in 20 zones.
pub fn large(n: usize) -> (tempdir::Dir, Board) {
    let dir = tempdir::Dir::new();
    for d in ["images", "videos", "texts"] {
        std::fs::create_dir_all(dir.0.join(d)).unwrap();
    }
    let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/tall.png")).unwrap();
    let clip = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/files/clip.mp4")).unwrap();
    for i in 0..n {
        match i % 20 {
            0..=10 => std::fs::write(dir.0.join(format!("images/p{i}.png")), &png),
            11..=17 => std::fs::write(dir.0.join(format!("texts/t{i}.md")), format!("harbor light before the storm {i}\nslow pan over wet stone")),
            _ => std::fs::write(dir.0.join(format!("videos/v{i}.mp4")), &clip),
        }
        .unwrap();
    }
    let mut b = Board::open(&dir.0).unwrap();
    for z in 0..20 {
        let at = [(z % 5) as f64 * 3000.0, (z / 5) as f64 * 3000.0, 2800.0, 2800.0];
        b.add_zone(&format!("Scene {z}"), None, at, None).unwrap();
    }
    for (k, id) in ids(&b).iter().enumerate() {
        let at = ItemPatch { x: Some((k % 100) as f64 * 150.0), y: Some((k / 100) as f64 * 400.0), ..Default::default() };
        b.update(id, at).unwrap();
    }
    b.save().unwrap();
    b.take_changes();
    (dir, b)
}

/// Every item's id, in the board's order.
pub fn ids(b: &Board) -> Vec<String> {
    b.items().iter().map(|i| i.id.clone()).collect()
}

/// A board as the app keeps it: after each change, it's saved if its index
/// changed, the revision moves on, and the views are brought up to date
/// (`AppState::write` and `commit`).
pub struct Live {
    pub b: Board,
    pub views: Views,
    pub rev: u64,
}

impl Live {
    pub fn new(b: Board) -> Live {
        Live { views: Views::new(&b, 1), b, rev: 1 }
    }

    /// What a change did, made known. -> what changed.
    pub fn commit(&mut self) -> Changes {
        let changes = self.b.take_changes();
        if changes.index {
            self.b.save().unwrap();
        }
        if !changes.is_empty() {
            self.rev += 1;
            self.views.apply(&self.b, &changes, self.rev);
        }
        changes
    }

    /// The board for the web page, all of it or what changed after `since`.
    pub fn page(&self, since: Option<u64>) -> String {
        self.views.page(&self.b, self.rev, since, vec![])
    }

    /// The whole board for the web page, from nothing: views made anew.
    pub fn whole(&self) -> String {
        Views::new(&self.b, self.rev).page(&self.b, self.rev, None, vec![])
    }
}

pub mod tempdir {
    /// A folder that's removed when it's dropped.
    pub struct Dir(pub std::path::PathBuf);

    impl Dir {
        pub fn new() -> Dir {
            use std::sync::atomic::{AtomicU64, Ordering};
            // (only to tell this test's folders apart)
            static N: AtomicU64 = AtomicU64::new(0);
            let p = std::env::temp_dir().join(format!("moodboard-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
