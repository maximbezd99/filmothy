//! Lists `src/web/`'s files for the app to serve, and makes ffmpeg available.

use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

/// Static GPL builds, with the x264 that rendering needs.
const FFMPEG_VERSION: &str = "9.1";
const FFMPEG_URL: &str = "https://ffmpeg.martin-riedl.de/download";

/// (platform, folder on the server, SHA-256 of ffmpeg.zip, of ffprobe.zip)
const FFMPEG_BUILDS: &[(&str, &str, &str, &str)] = &[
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

fn main() {
    ffmpeg();
    packs();
    println!("cargo:rerun-if-changed=src/web");
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web");
    let mut files = vec![];
    walk(&web, &web, &mut files);
    files.sort();
    let mut out = String::from(
        "/// The UI's files, built into the app: where each is served, its type and content.\n\
         pub const UI: &[(&str, &str, &str)] = &[\n",
    );
    for rel in files {
        let mime = match Path::new(&rel).extension().and_then(|e| e.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("json") => "application/json",
            Some("svg") => "image/svg+xml",
            _ => continue,
        };
        let path = if rel == "index.html" { "/".to_string() } else { format!("/{rel}") };
        let file = web.join(&rel);
        out += &format!("    ({path:?}, {mime:?}, include_str!({:?})),\n", file.to_string_lossy());
    }
    out += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("ui.rs"), out).unwrap();
}

/// The asset packs, as `BUILT_IN` in src/server/packs.rs.
fn packs() {
    println!("cargo:rerun-if-changed=packs");
    let all = Path::new(env!("CARGO_MANIFEST_DIR")).join("packs");
    let sorted = |dir: &Path| {
        let mut found: Vec<_> = fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        found.sort();
        found
    };
    let mut out = String::from("/// Each pack: what it says (JSON), and its items' pictures (WebP) by item id.\nconst BUILT_IN: &[BuiltIn] = &[\n");
    for dir in sorted(&all).into_iter().filter(|d| d.join("pack.json").is_file()) {
        out += &format!("    (include_str!({:?}), &[\n", dir.join("pack.json").to_string_lossy());
        for t in sorted(&dir.join("thumbs")).into_iter().filter(|p| p.extension().is_some_and(|x| x == "webp")) {
            out += &format!("        ({:?}, include_bytes!({:?})),\n", t.file_stem().unwrap().to_string_lossy(), t.to_string_lossy());
        }
        out += "    ]),\n";
    }
    out += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("packs.rs"), out).unwrap();
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "package.json" || name == "node_modules" {
            continue;
        }
        if p.is_dir() {
            walk(root, &p, out);
        } else {
            out.push(p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"));
        }
    }
}

/// ffmpeg and ffprobe, which the app runs beside it: one pinned release, downloaded once into a cache
/// every build shares. `MOODBOARD_FFMPEG_DIR=<folder with ffmpeg and ffprobe>` uses those instead.
fn ffmpeg() {
    println!("cargo:rerun-if-env-changed=MOODBOARD_FFMPEG_DIR");
    let dir = match env::var_os("MOODBOARD_FFMPEG_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => download_ffmpeg().unwrap_or_else(|e| no_ffmpeg(&e)),
    };
    let dir = dir.canonicalize().unwrap_or_else(|_| no_ffmpeg(&format!("{} doesn't exist", dir.display())));
    for tool in ["ffmpeg", "ffprobe"] {
        let exe = dir.join(exe(tool));
        let works = Command::new(&exe).arg("-version").output().is_ok_and(|o| o.status.success());
        if !works {
            no_ffmpeg(&format!("{} doesn't run", exe.display()));
        }
    }
    println!("cargo:rustc-env=MOODBOARD_FFMPEG_DIR={}", dir.display());
}

fn exe(tool: &str) -> String {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") { format!("{tool}.exe") } else { tool.to_string() }
}

fn download_ffmpeg() -> Result<PathBuf, String> {
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let platform = format!("{os}-{arch}");
    let &(_, folder, ffmpeg_sum, ffprobe_sum) = FFMPEG_BUILDS.iter().find(|b| b.0 == platform)
        .ok_or_else(|| format!("there's no ffmpeg build for {platform} to download: set MOODBOARD_FFMPEG_DIR to a folder with ffmpeg and ffprobe"))?;
    let dir = ffmpeg_cache()?.join(format!("{FFMPEG_VERSION}-{platform}"));
    fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    for (tool, sum) in [("ffmpeg", ffmpeg_sum), ("ffprobe", ffprobe_sum)] {
        let to = dir.join(tool);
        if to.is_file() {
            continue;
        }
        let url = format!("{FFMPEG_URL}/{folder}/{tool}.zip");
        println!("cargo:warning=downloading {tool} {FFMPEG_VERSION} (once, into {})", dir.display());
        let zip = get(&url)?;
        let got = hex(&Sha256::digest(&zip));
        if got != sum {
            return Err(format!("{url} isn't the file expected (SHA-256 {got}, not {sum})"));
        }
        unzip(&zip, tool, &to)?;
    }
    Ok(dir)
}

fn ffmpeg_cache() -> Result<PathBuf, String> {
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

fn unzip(zip: &[u8], name: &str, to: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| format!("{name}.zip can't be read: {e}"))?;
    let mut file = archive.by_name(name).map_err(|e| format!("{name}.zip has no {name}: {e}"))?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes).map_err(|e| format!("{name}.zip can't be read: {e}"))?;
    // Moved into place whole: a build stopped halfway leaves nothing half-written.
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

fn no_ffmpeg(why: &str) -> ! {
    eprintln!("\nffmpeg is needed to build Moodboard: {why}\n");
    std::process::exit(1)
}
