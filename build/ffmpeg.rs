//! ffmpeg and ffprobe, which the app runs to read, cut and render video and
//! sound. They're separate programs beside the app, not part of it: one pinned
//! release for each platform is downloaded here, once, checked against its
//! SHA-256 and kept in a cache shared by every build. Without them the build
//! fails: the app can't render timelines.
//!
//! `MOODBOARD_FFMPEG_DIR=<folder with ffmpeg and ffprobe>` uses those instead.
//! The folder is compiled in as `MOODBOARD_FFMPEG_DIR`; the app looks next to
//! itself first (the macOS app carries its own copy), then there.

use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

/// The release that's used: Martin Riedl's static builds of ffmpeg 9.1
/// (GPL, with x264), https://ffmpeg.martin-riedl.de.
const VERSION: &str = "9.1";
const BASE: &str = "https://ffmpeg.martin-riedl.de/download";

/// (platform, folder on the server, SHA-256 of ffmpeg.zip, of ffprobe.zip)
const BUILDS: &[(&str, &str, &str, &str)] = &[
    ("macos-aarch64", "macos/arm64/1795207104_9.1",
        "1f66e9a690a7f1c9e60b012379f8869c11818d1797f45b21dbb2f2564ba61ae1",
        "6ef2df5f575042923a28537ab37adf936f28bf3e7b85de23a1447ed447ec1dbd"),
    ("macos-x86_64", "macos/amd64/1795212433_9.1",
        "35b3d82cccc2c1d644d49d15f5e57eb913a08ef68f798042c90eecec62c51f1e",
        "41ca7b7cba7992e33f1da3f1bf54db8ec103a4d387b1bfac3162062e8b1074ad"),
    ("linux-x86_64", "linux/amd64/1795205506_9.1",
        "707d4fa675932cc310e39e1506ac9224049786119689e345fed1c453a8a0896e",
        "5e4c53c9c86d6371027efa83d62c2cea00e02ded0234d8cc952d06c9259e4b33"),
    ("linux-aarch64", "linux/arm64/1795204341_9.1",
        "e42242dd20b01cf9fe6cff1902b6e5e72be07c2b551d95abc8f332cdb0ff7d86",
        "a1561aa2136bce9f51dac9b13be4480466a3031f82907d551619dcdc3b867ccc"),
];

/// Make ffmpeg and ffprobe available to the app, or stop the build saying why.
pub fn provide() {
    println!("cargo:rerun-if-env-changed=MOODBOARD_FFMPEG_DIR");
    let dir = match env::var_os("MOODBOARD_FFMPEG_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => download().unwrap_or_else(|e| fail(&e)),
    };
    let dir = dir.canonicalize().unwrap_or_else(|_| fail(&format!("{} doesn't exist", dir.display())));
    for tool in ["ffmpeg", "ffprobe"] {
        let exe = dir.join(exe(tool));
        let works = Command::new(&exe).arg("-version").output().is_ok_and(|o| o.status.success());
        if !works {
            fail(&format!("{} doesn't run", exe.display()));
        }
    }
    println!("cargo:rustc-env=MOODBOARD_FFMPEG_DIR={}", dir.display());
}

fn exe(tool: &str) -> String {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") { format!("{tool}.exe") } else { tool.to_string() }
}

/// The pinned release for the platform being built for, in the cache. -> its folder.
fn download() -> Result<PathBuf, String> {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let platform = format!("{os}-{arch}");
    let &(_, folder, ffmpeg_sum, ffprobe_sum) = BUILDS.iter().find(|b| b.0 == platform)
        .ok_or_else(|| format!("there's no ffmpeg build for {platform} to download: set MOODBOARD_FFMPEG_DIR to a folder with ffmpeg and ffprobe"))?;
    let dir = cache()?.join(format!("{VERSION}-{platform}"));
    fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    for (tool, sum) in [("ffmpeg", ffmpeg_sum), ("ffprobe", ffprobe_sum)] {
        let to = dir.join(tool);
        if to.is_file() {
            continue;
        }
        let url = format!("{BASE}/{folder}/{tool}.zip");
        println!("cargo:warning=downloading {tool} {VERSION} (once, into {})", dir.display());
        let zip = get(&url)?;
        let got = hex(&Sha256::digest(&zip));
        if got != sum {
            return Err(format!("{url} isn't the file expected (SHA-256 {got}, not {sum})"));
        }
        unzip(&zip, tool, &to)?;
    }
    Ok(dir)
}

/// Where downloads are kept: ~/.cache/moodboard/ffmpeg (or the platform's cache folder).
fn cache() -> Result<PathBuf, String> {
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")).map(PathBuf::from);
    let base = env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .or_else(|| home.map(|h| h.join(".cache")))
        .ok_or("no home folder to keep ffmpeg in: set MOODBOARD_FFMPEG_DIR")?;
    Ok(base.join("moodboard").join("ffmpeg"))
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let fail = |e: &dyn std::fmt::Display| format!("couldn't download {url}: {e} (set MOODBOARD_FFMPEG_DIR to use an ffmpeg you have)");
    let mut body = ureq::get(url).call().map_err(|e| fail(&e))?.into_body();
    let mut bytes = vec![];
    body.as_reader().read_to_end(&mut bytes).map_err(|e| fail(&e))?;
    Ok(bytes)
}

/// Take `name` out of a zip file, into `to` (written whole, then moved there, so
/// a build stopped halfway leaves nothing half-written behind).
fn unzip(zip: &[u8], name: &str, to: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| format!("{name}.zip can't be read: {e}"))?;
    let mut file = archive.by_name(name).map_err(|e| format!("{name}.zip has no {name}: {e}"))?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).map_err(|e| format!("{name}.zip can't be read: {e}"))?;
    let part = to.with_extension("part");
    fs::write(&part, &bytes).map_err(|e| format!("couldn't write {}: {e}", part.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&part, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    fs::rename(&part, to).map_err(|e| e.to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn fail(why: &str) -> ! {
    eprintln!("\nffmpeg is needed to build Moodboard: {why}\n");
    std::process::exit(1)
}
