//! What the board's tools answer over MCP stays short and quick however much is on the board, and an argument they
//! don't know is refused: `cargo test --test agent_board -- --nocapture` prints each. evals/agent_board/run.js has
//! real assistants do everyday jobs.

use std::{path::Path, process::Command};

fn budgets(sizes: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let ok = Command::new("node").arg(root.join("evals/agent_board/budgets.js")).args([sizes, "--bin", env!("CARGO_BIN_EXE_filmothy")])
        .current_dir(root).status().expect("node runs").success();
    assert!(ok, "over budget, as printed above");
}

#[test]
fn answers_stay_short_and_quick() {
    budgets("S,XL");
}

/// 800 pages, one of 66,000 items: about a minute, in a release build.
#[test]
#[ignore]
fn on_a_board_a_hundred_times_as_large() {
    budgets("X100");
}
