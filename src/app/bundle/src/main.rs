//! `cargo app [--open]`: builds the app for the computer it runs on, in target/app:
//! Filmothy.app on a Mac with Apple Silicon, a folder with Filmothy.exe on Windows.

mod macos;
mod windows;

use std::{
    env::consts::EXE_SUFFIX,
    fs,
    path::{Path, PathBuf},
    process::{Command, exit},
};

const NAME: &str = "Filmothy";

fn main() {
    let open = std::env::args().skip(1).any(|a| a == "--open");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(3).unwrap();
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        macos::bundle(root, open);
    } else if cfg!(windows) {
        windows::bundle(root, open);
    } else {
        fail("cargo app builds the app for the computer it runs on: a Mac with Apple Silicon (M1 or later), or Windows.");
    }
}

/// The board, with its window.
fn build(root: &Path, target: &str, program: &str) -> PathBuf {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(cargo).current_dir(root).args(["build", "--release", "--features", "app", "--target", target]), "build the board");
    root.join("target").join(target).join("release").join(program)
}

/// ffmpeg and ffprobe beside the board in the app (it looks there first), the ones it was
/// built with (see build.rs), and what they are and where their source is.
fn ffmpeg(binary: &Path, programs: &Path, notices: &Path, from: &str) {
    let ask = |args: &[&str]| {
        let out = Command::new(binary).args(args).output().unwrap_or_else(|e| fail(&format!("couldn't ask the board where ffmpeg is: {e}")));
        if !out.status.success() {
            fail(&format!("the board has no ffmpeg: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let dir = PathBuf::from(ask(&["ffmpeg", "--dir"]));
    for tool in ["ffmpeg", "ffprobe"].map(|t| format!("{t}{EXE_SUFFIX}")) {
        let to = programs.join(&tool);
        fs::copy(dir.join(&tool), &to).unwrap_or_else(|e| fail(&format!("couldn't copy {tool} from {}: {e}", dir.display())));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&to, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let about = ask(&["ffmpeg"]);
    let about = about.split(" at ").next().unwrap();
    fs::write(notices.join("ffmpeg-NOTICE.txt"), format!("\
This app includes FFmpeg (ffmpeg and ffprobe, beside the app's own program), run as separate
programs to read and write video and sound.

{about}

FFmpeg is free software, here licensed under the GNU General Public License, version 3
(https://www.gnu.org/licenses/gpl-3.0.html); it is not part of this app's own code.
{from}
")).unwrap();
}

fn run(c: &mut Command, what: &str) {
    match c.status() {
        Ok(s) if s.success() => {}
        Ok(_) => fail(&format!("couldn't {what}")),
        Err(e) => fail(&format!("couldn't {what}: {e}")),
    }
}

fn fail(why: &str) -> ! {
    eprintln!("{why}");
    exit(1)
}
