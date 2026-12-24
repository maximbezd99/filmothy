//! What the page costs a phone, on a large board: `cargo bench --bench browser`. Its suites are beside this;
//! tests/ui/run.js runs them, by name.

use std::{path::Path, process::Command};

fn main() {
    let status = Command::new("node").args(["run.js", "phone-memory", "phone-motion"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ui"))
        .env("FILMOTHY_BIN", env!("CARGO_BIN_EXE_filmothy")).status().expect("node runs");
    std::process::exit(status.code().unwrap_or(1));
}
