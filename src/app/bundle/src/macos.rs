use crate::{NAME, build, ffmpeg, run};
use std::{fs, path::{Path, PathBuf}, process::Command};

const ID: &str = "app.filmothy.Filmothy";

const FFMPEG_FROM: &str = "\
These builds are by Martin Riedl: https://ffmpeg.martin-riedl.de
Their source: https://ffmpeg.org/download.html, and how they're built:
https://git.martin-riedl.de/ffmpeg/build-script";

pub fn bundle(root: &Path, open: bool) {
    let binary = build(root, "aarch64-apple-darwin", "filmothy");

    // The bundle: Filmothy.app/Contents/{Info.plist, MacOS/filmothy, Resources/AppIcon.icns}
    let app = root.join("target/app").join(format!("{NAME}.app"));
    let _ = fs::remove_dir_all(&app);
    let contents = app.join("Contents");
    let (programs, resources) = (contents.join("MacOS"), contents.join("Resources"));
    for d in [&programs, &resources] {
        fs::create_dir_all(d).unwrap();
    }
    fs::copy(&binary, programs.join("filmothy")).unwrap();
    ffmpeg(&binary, &programs, &resources, FFMPEG_FROM);
    fs::write(contents.join("Info.plist"), info_plist(&version(root))).unwrap();
    icon(&root.join("src/app/macos/icon.png"), &resources.join("AppIcon.icns"));
    // Signed for this Mac ("ad hoc"): enough to run it here, not to hand it to others.
    // (what's inside first: ffmpeg and ffprobe, then the app)
    for tool in ["ffmpeg", "ffprobe"] {
        run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(programs.join(tool)), "sign ffmpeg");
    }
    run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(&app), "sign the app");

    println!("\nBuilt {}", app.display());
    println!("  Open it:          open {}", app.strip_prefix(root).unwrap_or(&app).display());
    println!("  Or keep it:       move it into /Applications");
    println!("  For AI assistants: {NAME}.app/Contents/MacOS/filmothy mcp   (MCP over stdin/stdout)");
    if open {
        run(Command::new("open").arg(&app), "open the app");
    }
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
  <key>CFBundleExecutable</key><string>filmothy</string>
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
