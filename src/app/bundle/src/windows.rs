use crate::{NAME, build, fail, ffmpeg};
use std::{fs, path::Path, process::Command};

const FFMPEG_FROM: &str = "\
These builds are by Gyan Doshi, with how they're built and their source:
https://www.gyan.dev/ffmpeg/builds";

/// A folder that runs from anywhere. Its icon is in the program already: build.rs puts it there.
#[expect(clippy::zombie_processes, reason = "the app stays open once this has ended")]
pub fn bundle(root: &Path, open: bool) {
    let binary = build(root, "x86_64-pc-windows-msvc", "filmothy.exe");

    let app = root.join("target").join("app").join(NAME);
    if app.exists() {
        fs::remove_dir_all(&app).unwrap_or_else(|e| fail(&format!("couldn't replace {} (is {NAME} open?): {e}", app.display())));
    }
    fs::create_dir_all(&app).unwrap();
    let program = app.join(format!("{NAME}.exe"));
    fs::copy(&binary, &program).unwrap();
    ffmpeg(&binary, &app, &app, FFMPEG_FROM);

    println!("\nBuilt {}", app.display());
    println!("  Open it:           {}", program.display());
    println!("  Or keep it:        move the whole folder where you like, then pin {NAME}.exe to Start or the taskbar");
    println!("  For AI assistants: {NAME}.exe mcp   (MCP over stdin/stdout)");
    if open {
        Command::new(&program).spawn().unwrap_or_else(|e| fail(&format!("couldn't open the app: {e}")));
    }
}
