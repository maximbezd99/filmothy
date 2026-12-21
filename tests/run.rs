//! `cargo test` runs all the tests: the API and MCP ones (tests/api) and the browser ones
//! (tests/ui). Both use the board from outside, as a running server, with their own folders,
//! ports and a stand-in for OpenRouter: they never touch your boards, settings or key, and cost
//! nothing. `cargo test api` or `cargo test ui` runs one of them.
//!
//! The Rust tests are beside this one, against the library: tests/props.rs (`cargo test props`),
//! tests/architecture.rs, tests/bench.rs (`cargo test --release -- --ignored bench`) and
//! tests/proofs.rs (`cargo kani --tests`).
//!
//! How quick the server is on a large board, over HTTP, isn't run by `cargo test`: build with
//! `cargo build --release`, then `node tests/speed/bench.js target/release/moodboard 30000`, or
//! `node tests/speed/bench.js --compare OLD_BINARY NEW_BINARY 30000` to set two builds side by
//! side (it says which measures got slower). The board is made once and kept in
//! target/speed-boards/.
//!
//! They need Node 18 or newer. What else the browser tests need is set up on their first run
//! (tests/ui/setup.js): their Node packages, and a headless browser of about 110 MB that
//! Playwright keeps in its own folder. By themselves: `node --test tests/api/*.test.js`; in
//! tests/ui, `node run.js`, or `node run.js zones phone` for some. What the browser tests said
//! is in tests/ui/out/.

use std::{path::Path, process::Command, sync::Mutex};

/// One at a time: the browser tests measure how smoothly the board moves, and what each
/// says stays together.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn node(dir: &str, args: &[&str]) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    // What they say goes straight to the terminal (cargo only holds back what tests print
    // themselves), so it can be followed as they run.
    let status = Command::new("node")
        .args(args)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(dir))
        // (already built by cargo: the tests don't build it again)
        .env("MOODBOARD_BIN", env!("CARGO_BIN_EXE_moodboard"))
        .status()
        .unwrap_or_else(|e| panic!("couldn't run node ({e}): these tests need Node 18 or newer"));
    assert!(status.success(), "{dir} failed: see above");
}

#[test]
fn api() {
    let files: Vec<String> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/api")).unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".test.js"))
        .collect();
    let mut args = vec!["--test", "--test-reporter=spec"];
    args.extend(files.iter().map(String::as_str));
    node("tests/api", &args);
}

#[test]
fn ui() {
    node("tests/ui", &["run.js"]);
}
