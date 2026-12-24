//! How long every tool and the REST API take to answer, on boards of different sizes: `cargo bench --bench answers`,
//! or `-- S,L,X100` for others (X100, a hundred times a real board, takes about a minute). See answers.js.

use std::{path::Path, process::Command};

fn main() {
    let sizes = std::env::args().skip(1).find(|a| !a.starts_with('-')).unwrap_or("S,XL".into());
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("benches/answers/answers.js");
    let status = Command::new("node").arg(script).arg(sizes).env("FILMOTHY_BIN", env!("CARGO_BIN_EXE_filmothy")).status().expect("node runs");
    std::process::exit(status.code().unwrap_or(1));
}
