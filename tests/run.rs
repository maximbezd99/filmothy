//! Runs the Node tests: `cargo test api` (tests/api), `cargo test ui` (tests/ui). They need Node 18 or newer.
//! By themselves: `node --test tests/api/*.test.js`; in tests/ui, `node run.js`, or `node run.js zones phone` for some.

use std::{path::Path, process::Command, sync::Mutex};

/// The browser tests measure how smoothly the board moves: nothing else may run meanwhile.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn node(dir: &str, args: &[&str]) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let status = Command::new("node")
        .args(args)
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(dir))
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
