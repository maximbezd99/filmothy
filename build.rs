//! Lists the web UI's files (everything in `web/` but `package.json`), so the
//! app serves each at its path: `web/board/view.js` at `/board/view.js`, and
//! `web/index.html` at `/`. And makes ffmpeg available (see build/ffmpeg.rs).

use std::{env, fs, path::Path};

#[path = "build/ffmpeg.rs"]
mod ffmpeg;

fn main() {
    ffmpeg::provide();
    println!("cargo:rerun-if-changed=web");
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let mut files = vec![];
    walk(&web, &web, &mut files);
    files.sort();
    let mut out = String::from("/// The UI's files, built into the app: where each is served, its type and content.\npub const UI: &[(&str, &str, &str)] = &[\n");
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
