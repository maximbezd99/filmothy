//! `cargo app [--open]`: builds target/app/Moodboard.app, for Apple Silicon Macs.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, exit},
};

const NAME: &str = "Moodboard";
const ID: &str = "app.moodboard.Moodboard";
const TARGET: &str = "aarch64-apple-darwin";

fn main() {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        fail("cargo app builds the Mac app, so it runs on a Mac with Apple Silicon (M1 or later).");
    }
    let open = std::env::args().skip(1).any(|a| a == "--open");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..").canonicalize().unwrap();

    // The board, with its window
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(cargo).current_dir(&root).args(["build", "--release", "--features", "app", "--target", TARGET]), "build the board");
    let binary = root.join("target").join(TARGET).join("release/moodboard");

    // The bundle: Moodboard.app/Contents/{Info.plist, MacOS/moodboard, Resources/AppIcon.icns}
    let app = root.join("target/app").join(format!("{NAME}.app"));
    let _ = fs::remove_dir_all(&app);
    let contents = app.join("Contents");
    for d in ["MacOS", "Resources"] {
        fs::create_dir_all(contents.join(d)).unwrap();
    }
    fs::copy(&binary, contents.join("MacOS/moodboard")).unwrap();
    ffmpeg(&binary, &contents);
    fs::write(contents.join("Info.plist"), info_plist(&version(&root))).unwrap();
    icon(&root.join("src/app/macos/icon.png"), &contents.join("Resources/AppIcon.icns"));
    // Signed for this Mac ("ad hoc"): enough to run it here, not to hand it to others.
    // (what's inside first: ffmpeg and ffprobe, then the app)
    for tool in ["ffmpeg", "ffprobe"] {
        run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(contents.join("MacOS").join(tool)), "sign ffmpeg");
    }
    run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app), "sign the app");

    println!("\nBuilt {}", app.display());
    println!("  Open it:          open {}", app.strip_prefix(&root).unwrap_or(&app).display());
    println!("  Or keep it:       move it into /Applications");
    println!("  For AI assistants: {NAME}.app/Contents/MacOS/moodboard mcp   (MCP over stdin/stdout)");
    if open {
        run(Command::new("open").arg(&app), "open the app");
    }
}

/// ffmpeg and ffprobe beside the board in the app (it looks there first), the ones it was
/// built with (see build.rs), and what they are and where their source is.
fn ffmpeg(binary: &Path, contents: &Path) {
    let ask = |args: &[&str]| {
        let out = Command::new(binary).args(args).output().unwrap_or_else(|e| fail(&format!("couldn't ask the board where ffmpeg is: {e}")));
        if !out.status.success() {
            fail(&format!("the board has no ffmpeg: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    let dir = PathBuf::from(ask(&["ffmpeg", "--dir"]));
    for tool in ["ffmpeg", "ffprobe"] {
        let to = contents.join("MacOS").join(tool);
        fs::copy(dir.join(tool), &to).unwrap_or_else(|e| fail(&format!("couldn't copy {tool} from {}: {e}", dir.display())));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&to, fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    let about = ask(&["ffmpeg"]);
    fs::write(contents.join("Resources/ffmpeg-NOTICE.txt"), format!("\
This app includes FFmpeg (ffmpeg and ffprobe, in Contents/MacOS), run as separate programs
to read and write video and sound.

{about}

FFmpeg is free software, here licensed under the GNU General Public License, version 3
(https://www.gnu.org/licenses/gpl-3.0.html); it is not part of this app's own code.
These builds are by Martin Riedl: https://ffmpeg.martin-riedl.de
Their source: https://ffmpeg.org/download.html, and how they're built:
https://git.martin-riedl.de/ffmpeg/build-script
")).unwrap();
}

/// The board's version, from its Cargo.toml.
fn version(root: &Path) -> String {
    let toml = fs::read_to_string(root.join("Cargo.toml")).unwrap();
    toml.lines()
        .find_map(|l| l.strip_prefix("version = \""))
        .and_then(|v| v.split('"').next())
        .unwrap_or("0.0.0")
        .to_string()
}

fn info_plist(version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>{NAME}</string>
  <key>CFBundleDisplayName</key><string>{NAME}</string>
  <key>CFBundleIdentifier</key><string>{ID}</string>
  <key>CFBundleExecutable</key><string>moodboard</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
"#
    )
}

/// The icon in every size macOS asks for, from one 1024 x 1024 picture.
fn icon(png: &Path, icns: &Path) {
    let set: PathBuf = icns.with_file_name("AppIcon.iconset");
    fs::create_dir_all(&set).unwrap();
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let out = set.join(format!("icon_{size}x{size}{suffix}.png"));
            let px = (size * scale).to_string();
            run(Command::new("sips").args(["-z", &px, &px]).arg(png).arg("--out").arg(&out).stdout(std::process::Stdio::null()), "make the icon");
        }
    }
    run(Command::new("iconutil").args(["-c", "icns"]).arg(&set).arg("-o").arg(icns), "make the icon");
    fs::remove_dir_all(&set).unwrap();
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
