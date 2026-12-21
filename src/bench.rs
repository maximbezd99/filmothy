//! How long the board's own work takes on a large board, without HTTP:
//! `cargo test --release bench -- --ignored --nocapture`.

use crate::board::{Board, ItemPatch};
use std::time::Instant;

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
    let ids: Vec<String> = b.index.items.iter().map(|i| i.id.clone()).collect();
    for (k, id) in ids.iter().enumerate() {
        let item = b.index.items.iter_mut().find(|i| &i.id == id).unwrap();
        (item.x, item.y) = ((k % 100) as f64 * 150.0, (k / 100) as f64 * 400.0);
    }
    b.save().unwrap();
    (dir, b)
}

pub mod tempdir {
    /// A folder that's removed when it's dropped.
    pub struct Dir(pub std::path::PathBuf);
    impl Dir {
        pub fn new() -> Dir {
            use std::sync::atomic::{AtomicU64, Ordering};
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

/// The median of `n` runs of `f`, in milliseconds.
fn time(n: usize, mut f: impl FnMut(usize)) -> f64 {
    let mut t: Vec<f64> = (0..n).map(|i| { let a = Instant::now(); f(i); a.elapsed().as_secs_f64() * 1000.0 }).collect();
    t.sort_by(f64::total_cmp);
    t[n / 2]
}

#[test]
#[ignore]
fn bench() {
    let (_dir, mut b) = large(3000);
    let ids: Vec<String> = b.index.items.iter().map(|i| i.id.clone()).collect();
    let mut out = vec![];
    out.push(("page_view (all)", time(20, |_| { crate::board::bump_rev(); crate::views::page_view(&b, None); })));
    out.push(("page_view (same rev)", time(20, |_| { crate::views::page_view(&b, None); })));
    out.push(("save", time(20, |_| b.save().unwrap())));
    out.push(("update (move)", time(20, |i| { b.update(&ids[i * 37 % ids.len()], ItemPatch { x: Some(i as f64), ..Default::default() }).unwrap(); })));
    let mut k = 0;
    let mut since = vec![];
    for _ in 0..20 {
        let rev = crate::board::rev();
        b.update(&ids[k * 37 % ids.len()], ItemPatch { x: Some(k as f64), ..Default::default() }).unwrap();
        k += 1;
        let a = Instant::now();
        crate::views::page_view(&b, Some(rev));
        since.push(a.elapsed().as_secs_f64() * 1000.0);
    }
    since.sort_by(f64::total_cmp);
    out.push(("page_view since, after a move", since[10]));
    out.push(("rescan", time(10, |_| { b.rescan().unwrap(); })));
    out.push(("pick (tag)", time(20, |_| { crate::ops::pick(&b, &crate::ops::Pick { tag: Some("Scene 3".into()), ..Default::default() }).unwrap(); })));
    out.push(("add_text", time(10, |i| { b.add_text(&format!("bench {i}"), Default::default()).unwrap(); })));
    for (what, ms) in out {
        eprintln!("{what:32} {ms:9.3} ms");
    }
}

#[test]
#[ignore]
fn bench_since_loop() {
    let (_dir, mut b) = large(3000);
    let ids: Vec<String> = b.index.items.iter().map(|i| i.id.clone()).collect();
    crate::views::page_view(&b, None);
    let mut spent = 0.0;
    for k in 0..300 {
        let rev = crate::board::rev();
        b.index.items[k * 37 % ids.len()].x += 1.0;
        crate::board::bump_rev();
        let a = Instant::now();
        crate::views::page_view(&b, Some(rev));
        spent += a.elapsed().as_secs_f64();
    }
    eprintln!("since after a change (no save): {:.3} ms", spent * 1000.0 / 300.0);
}

#[test]
#[ignore]
fn bench_rescan_loop() {
    let (_dir, mut b) = large(3000);
    let a = Instant::now();
    for _ in 0..200 {
        b.rescan().unwrap();
    }
    eprintln!("rescan: {:.3} ms", a.elapsed().as_secs_f64() * 1000.0 / 200.0);
}
