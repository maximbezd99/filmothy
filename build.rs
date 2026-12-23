//! Lists `web/`'s files for the app to serve, and makes ffmpeg available.

use std::{env, fs, path::Path};

#[path = "build/ffmpeg.rs"]
mod ffmpeg;

fn main() {
    ffmpeg::provide();
    packs();
    println!("cargo:rerun-if-changed=web");
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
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

/// The asset packs, as `BUILT_IN` in src/packs.rs.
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
