//! How long the board's own work takes on a large board, without HTTP:
//! `cargo test --release --test bench -- --ignored --nocapture`.

mod common;

use common::{Live, ids, large};
use moodboard::app::{Pick, pick};
use moodboard::board::ItemPatch;
use std::time::Instant;

/// The median of `n` runs of `f`, in milliseconds.
fn time(n: usize, mut f: impl FnMut(usize)) -> f64 {
    let mut t: Vec<f64> = (0..n).map(|i| { let a = Instant::now(); f(i); a.elapsed().as_secs_f64() * 1000.0 }).collect();
    t.sort_by(f64::total_cmp);
    t[n / 2]
}

fn moved(i: usize) -> ItemPatch {
    ItemPatch { x: Some(i as f64), ..Default::default() }
}

#[test]
#[ignore]
fn bench() {
    let (_dir, b) = large(3000);
    let ids = ids(&b);
    let mut live = Live::new(b);
    let mut out = vec![];
    out.push(("page_view (all)", time(20, |_| { live.page(None); })));
    out.push(("views made anew", time(20, |_| { live.whole(); })));
    out.push(("save", time(20, |_| live.b.save().unwrap())));
    out.push(("update (move)", time(20, |i| { live.b.update(&ids[i * 37 % ids.len()], moved(i)).unwrap(); live.commit(); })));
    let mut since = vec![];
    for k in 0..20 {
        let rev = live.rev;
        live.b.update(&ids[k * 37 % ids.len()], moved(k)).unwrap();
        live.commit();
        let a = Instant::now();
        live.page(Some(rev));
        since.push(a.elapsed().as_secs_f64() * 1000.0);
    }
    since.sort_by(f64::total_cmp);
    out.push(("page_view since, after a move", since[10]));
    out.push(("rescan", time(10, |_| { live.b.rescan().unwrap(); live.commit(); })));
    out.push(("pick (tag)", time(20, |_| { pick(&live.b, &Pick { tag: Some("Scene 3".into()), ..Default::default() }).unwrap(); })));
    out.push(("add_text", time(10, |i| { live.b.add_text(&format!("bench {i}"), Default::default()).unwrap(); live.commit(); })));
    for (what, ms) in out {
        eprintln!("{what:32} {ms:9.3} ms");
    }
}

#[test]
#[ignore]
fn bench_since_loop() {
    let (_dir, b) = large(3000);
    let ids = ids(&b);
    let mut live = Live::new(b);
    let mut spent = 0.0;
    for k in 0..300 {
        let rev = live.rev;
        let x = live.b.item(&ids[k * 37 % ids.len()]).unwrap().x + 1.0;
        live.b.update(&ids[k * 37 % ids.len()], ItemPatch { x: Some(x), ..Default::default() }).unwrap();
        // (no save: only what's shown)
        let changes = live.b.take_changes();
        live.rev += 1;
        live.views.apply(&live.b, &changes, live.rev);
        let a = Instant::now();
        live.page(Some(rev));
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
