//! `cargo test` runs all the tests: the API and MCP ones (tests/api) and the browser ones
//! (tests/ui). Both use the board from outside, as a running server, with their own folders,
//! ports and a stand-in for OpenRouter: they never touch your boards, settings or key, and cost
//! nothing. `cargo test api` or `cargo test ui` runs one of them.
//!
//! They need Node 18 or newer. The browser tests also need, once:
//!     cd tests/ui && npm ci && npx --yes playwright install chromium-headless-shell
//! Run them by themselves: `node --test tests/api/*.test.js`; in tests/ui, `node run.js`, or
//! `node run.js zones phone` for some. What the browser tests said is in tests/ui/out/.

use std::{path::Path, process::Command, sync::Mutex};

/// One at a time: the browser tests measure how smoothly the board moves.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn node(dir: &str, args: &[&str]) {
    let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let out = Command::new("node")
        .args(args)
        .current_dir(&dir)
        // (already built by cargo: the tests don't build it again)
        .env("MOODBOARD_BIN", env!("CARGO_BIN_EXE_moodboard"))
        .output()
        .unwrap_or_else(|e| panic!("couldn't run node ({e}): these tests need Node 18 or newer"));
    let said = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{said}");
}

#[test]
fn api() {
    let files: Vec<String> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/api")).unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".test.js"))
        .collect();
    let mut args = vec!["--test", "--test-reporter=dot"];
    args.extend(files.iter().map(String::as_str));
    node("tests/api", &args);
}

#[test]
fn ui() {
    let ui = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ui");
    assert!(ui.join("node_modules").is_dir(), "the browser tests aren't set up: cd tests/ui && npm ci && npx --yes playwright install chromium-headless-shell");
    node("tests/ui", &["run.js"]);
}
