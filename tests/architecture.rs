//! The server's structure, measured against its targets:
//! `cargo test --test architecture -- --nocapture` prints every measure.

#[path = "architecture/checks.rs"]
mod checks;

use checks::lines_where;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const LAYERS: &[(&str, u8)] = &[
    ("error", 0),
    ("takes", 1),
    ("media", 0),
    ("packs", 0),
    ("board", 1),
    ("config", 1),
    ("openrouter", 1),
    ("app", 2),
    ("auth", 2),
    ("http", 3),
    ("mcp", 3),
    ("lib", 4),
    ("main", 4),
    ("run", 4),
    ("window", 4),
];

const TEST_MARKS: &[&str] = &["#[test]", "cfg(test)", "cfg(kani)", "kani::", "proptest"];

const WEB_CRATES: &[&str] = &["axum", "tower_http", "utoipa::openapi", "hyper"];

struct Source {
    /// Relative to src/server/, with `/`.
    rel: String,
    module: String,
    /// Without comments.
    text: String,
    raw: String,
}

/// The Rust files in `at`, or the one it is, their paths from `base`.
fn sources(at: &str, base: &str) -> Vec<Source> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "node_modules") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![];
    let at = repo.join(at);
    if at.is_dir() { walk(&at, &mut files) } else { files.push(at) }
    files.sort();
    files.into_iter().map(|p| {
        let rel = p.strip_prefix(repo.join(base)).unwrap().to_string_lossy().replace('\\', "/");
        let first = rel.split('/').next().unwrap();
        let module = first.trim_end_matches(".rs").to_string();
        let raw = fs::read_to_string(&p).unwrap();
        Source { rel, module, text: without_comments(&raw), raw }
    }).collect()
}

fn without_comments(text: &str) -> String {
    let mut out = String::new();
    for l in text.lines() {
        let code = match l.find("//") {
            Some(i) if !l[..i].contains('"') => &l[..i],
            _ => l,
        };
        out.push_str(code);
        out.push('\n');
    }
    out
}

fn layer(module: &str) -> Option<u8> {
    LAYERS.iter().find(|(m, _)| *m == module).map(|(_, l)| *l)
}

fn uses(s: &Source) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let t = &s.text;
    let mut from = 0;
    while let Some(i) = t[from..].find("crate::").map(|i| i + from) {
        let rest = &t[i + 7..];
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if !name.is_empty() && name.chars().next().unwrap().is_lowercase() {
            out.insert(name);
        } else if rest.starts_with('{') {
            // use crate::{a::.., b, c::{..}}
            let end = rest.find(';').unwrap_or(rest.len());
            let mut depth = 0;
            let mut word = String::new();
            for c in rest[..end].chars() {
                match c {
                    '{' => { depth += 1; word.clear(); }
                    '}' => { depth -= 1; word.clear(); }
                    ',' | ' ' | '\n' => word.clear(),
                    ':' if depth == 1 && !word.is_empty() => { out.insert(std::mem::take(&mut word)); }
                    ':' => word.clear(),
                    c if depth == 1 => word.push(c),
                    _ => {}
                }
                if depth == 1 && c == ',' {
                    word.clear();
                }
            }
            for w in rest[..end].trim_matches(|c| c == '{' || c == '}').split(',') {
                let w = w.trim();
                if !w.contains(':') && !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_') {
                    out.insert(w.to_string());
                }
            }
        }
        from = i + 7;
    }
    // main.rs uses the library by its name.
    if s.module == "main" {
        for (m, _) in LAYERS {
            if t.contains(&format!("filmothy::{m}")) {
                out.insert(m.to_string());
            }
        }
    }
    out.remove(&s.module);
    out.retain(|m| layer(m).is_some() || !["self", "super"].contains(&m.as_str()));
    out
}

/// (name, lines) of each.
fn functions(s: &Source) -> Vec<(String, usize)> {
    let lines: Vec<&str> = s.text.lines().collect();
    let mut out = vec![];
    for (n, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        let is_fn = ["fn ", "pub fn ", "async fn ", "pub async fn ", "pub(crate) fn ", "pub(crate) async fn ", "const fn ", "pub const fn "]
            .iter().any(|p| t.starts_with(p));
        if !is_fn || !l.contains('(') {
            continue;
        }
        let name: String = t.split("fn ").nth(1).unwrap_or("").chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let indent = l.len() - t.len();
        // A trait's declaration without a body ends at `;`.
        let mut end = n;
        let mut opened = false;
        for (k, m) in lines.iter().enumerate().skip(n) {
            if m.contains('{') {
                opened = true;
            }
            if !opened && m.trim_end().ends_with(';') {
                break;
            }
            if opened && (m.len() - m.trim_start().len() == indent) && m.trim_start().starts_with('}') {
                end = k;
                break;
            }
            if opened && k == n && m.trim_end().ends_with('}') {
                end = k;
                break;
            }
        }
        out.push((format!("{}::{name}", s.rel), end - n + 1));
    }
    out
}

/// Kept by nothing: these last as long as what's asked does.
const STATICS: &[(&str, &str, &str)] = &[("app/history.rs", "CALLER", "who's asking, for all that's done to answer it")];

fn statics(s: &Source) -> Vec<String> {
    s.text.lines().enumerate().filter_map(|(n, l)| {
        let t = l.trim_start();
        let found = t.starts_with("static ") || t.starts_with("pub static ") || t.starts_with("pub(crate) static ")
            || t.contains("thread_local!") || t.contains("lazy_static!");
        let said_why = STATICS.iter().any(|(file, name, _)| s.rel == *file && t.starts_with(&format!("static {name}:")));
        (found && !said_why).then(|| format!("{}:{}  {}", s.rel, n + 1, t.chars().take(70).collect::<String>()))
    }).collect()
}

/// Groups of modules that depend on each other, by Tarjan's algorithm.
fn cycles(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<Vec<String>> {
    struct T<'a> {
        g: &'a BTreeMap<String, BTreeSet<String>>,
        index: BTreeMap<&'a str, usize>,
        low: BTreeMap<&'a str, usize>,
        stack: Vec<&'a str>,
        on: BTreeSet<&'a str>,
        n: usize,
        out: Vec<Vec<String>>,
    }
    impl<'a> T<'a> {
        fn visit(&mut self, v: &'a str) {
            self.index.insert(v, self.n);
            self.low.insert(v, self.n);
            self.n += 1;
            self.stack.push(v);
            self.on.insert(v);
            for w in self.g.get(v).into_iter().flatten() {
                let w = w.as_str();
                if !self.g.contains_key(w) {
                    continue;
                }
                if !self.index.contains_key(w) {
                    self.visit(w);
                    let l = self.low[w].min(self.low[v]);
                    self.low.insert(v, l);
                } else if self.on.contains(w) {
                    let l = self.index[w].min(self.low[v]);
                    self.low.insert(v, l);
                }
            }
            if self.low[v] == self.index[v] {
                let mut group = vec![];
                loop {
                    let w = self.stack.pop().unwrap();
                    self.on.remove(w);
                    group.push(w.to_string());
                    if w == v {
                        break;
                    }
                }
                if group.len() > 1 {
                    group.sort();
                    self.out.push(group);
                }
            }
        }
    }
    let mut t = T { g: graph, index: BTreeMap::new(), low: BTreeMap::new(), stack: vec![], on: BTreeSet::new(), n: 0, out: vec![] };
    for v in graph.keys() {
        if !t.index.contains_key(v.as_str()) {
            t.visit(v);
        }
    }
    t.out
}

struct Measure {
    name: &'static str,
    value: usize,
    target: usize,
    detail: Vec<String>,
}

fn measure() -> Vec<Measure> {
    let src = sources("src/server", "src/server");
    let around: Vec<Source> = ["tests", "benches", "build.rs"].iter().flat_map(|at| sources(at, "")).collect();
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut upward = vec![];
    let mut unknown = BTreeSet::new();
    for s in &src {
        let deps = uses(s);
        for d in &deps {
            match (layer(&s.module), layer(d)) {
                (Some(a), Some(b)) if b >= a && !(a == 4 && b == 4) => upward.push(format!("{} ({a}) uses {d} ({b})", s.rel)),
                (None, _) => { unknown.insert(s.module.clone()); }
                (_, None) => { unknown.insert(d.clone()); }
                _ => {}
            }
        }
        graph.entry(s.module.clone()).or_default().extend(deps);
    }
    upward.sort();
    upward.dedup();
    let inner_cycles = cycles(&checks::inner_graph(&src));
    let cycles = cycles(&graph);

    let uses = |s: &Source, c: &str| s.text.contains(&format!("{c}::")) || s.text.contains(&format!("use {c}"));
    let web_below: Vec<String> = src.iter()
        .filter(|s| layer(&s.module).is_some_and(|l| l < 3))
        .flat_map(|s| WEB_CRATES.iter().filter(move |c| uses(s, c)).map(move |c| format!("{} uses {c}", s.rel)))
        .collect();
    let env = lines_where(src.iter().filter(|s| s.module != "main"), |l| l.contains("env::var"));
    let statics: Vec<String> = src.iter().flat_map(statics).collect();
    let test_code: Vec<String> = src.iter()
        .flat_map(|s| s.raw.lines().enumerate().map(move |(n, l)| (s, n, l)))
        .filter(|(_, _, l)| TEST_MARKS.iter().any(|m| l.contains(m)))
        .map(|(s, n, _)| format!("{}:{}", s.rel, n + 1))
        .collect();
    let board_data = lines_where(src.iter().filter(|s| s.module != "board"), |l| l.contains(".index."));
    let by_hand = |l: &str| l.contains("\"type\": \"") && !l.contains("\"text\"") && !l.contains("\"image\"");
    let mcp_schema = lines_where(src.iter().filter(|s| s.module == "mcp"), by_hand);
    let mut files: Vec<(String, usize)> = src.iter().map(|s| (s.rel.clone(), s.text.lines().count())).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.1));
    let mut fns: Vec<(String, usize)> = src.iter().flat_map(functions).collect();
    fns.sort_by_key(|f| std::cmp::Reverse(f.1));
    const MAX_FILE: usize = 400;
    const MAX_FN: usize = 60;
    let big_files: Vec<String> = files.iter().filter(|f| f.1 > MAX_FILE).map(|f| format!("{} ({} lines)", f.0, f.1)).collect();
    let big_fns: Vec<String> = fns.iter().filter(|f| f.1 > MAX_FN).map(|f| format!("{} ({} lines)", f.0, f.1)).collect();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dead_paths = checks::dead_paths(src.iter().chain(&around), repo);
    let reaching_up = checks::reaching_up(&src);
    let many_params = checks::many_params(&src);
    let long_lines = checks::long_lines(src.iter().chain(&around));
    let thrown_away = checks::thrown_away(&src);
    let same_names = checks::same_names(&src);
    vec![
        Measure { name: "mutable statics and thread locals", value: statics.len(), target: 0, detail: statics },
        Measure { name: "test code in src/server/", value: test_code.len(), target: 0, detail: test_code },
        Measure { name: "environment read outside main.rs", value: env.len(), target: 0, detail: env },
        Measure { name: "uses of a module in the same or a higher layer", value: upward.len(), target: 0, detail: upward },
        Measure { name: "cycles between top-level modules", value: cycles.len(), target: 0, detail: cycles.iter().map(|c| c.join(" <-> ")).collect() },
        Measure { name: "web framework used below the ways in", value: web_below.len(), target: 0, detail: web_below },
        Measure { name: "board data reached outside the board", value: board_data.len(), target: 0, detail: board_data },
        Measure { name: "MCP input schemas written by hand", value: mcp_schema.len(), target: 0, detail: mcp_schema },
        Measure { name: "cycles among a module's parts", value: inner_cycles.len(), target: 0, detail: inner_cycles.iter().map(|c| c.join(" <-> ")).collect() },
        Measure { name: "uses reaching up two modules (super::super::)", value: reaching_up.len(), target: 0, detail: reaching_up },
        Measure { name: "functions taking more than 6 parameters", value: many_params.len(), target: 0, detail: many_params },
        Measure { name: "results thrown away in app/ and media/, not said why", value: thrown_away.len(), target: 0, detail: thrown_away },
        Measure { name: "pub types named alike", value: same_names.len(), target: 0, detail: same_names },
        Measure { name: "paths named in comments that aren't there", value: dead_paths.len(), target: 0, detail: dead_paths },
        Measure { name: "lines over 160 characters, tests included", value: long_lines.len(), target: 0, detail: long_lines },
        Measure { name: "modules not in a layer", value: unknown.len(), target: 0, detail: unknown.into_iter().collect() },
        Measure { name: "files over 400 lines", value: big_files.len(), target: 0, detail: big_files },
        Measure { name: "functions over 60 lines", value: big_fns.len(), target: 0, detail: big_fns },
        Measure { name: "largest file (lines)", value: files[0].1, target: MAX_FILE, detail: vec![files[0].0.clone()] },
        Measure { name: "largest function (lines)", value: fns[0].1, target: MAX_FN, detail: vec![fns[0].0.clone()] },
        Measure { name: "source files", value: files.len(), target: usize::MAX, detail: vec![] },
        Measure { name: "lines of code (no tests, no comments)", value: files.iter().map(|f| f.1).sum(), target: usize::MAX, detail: vec![] },
    ]
}

#[test]
fn structure() {
    let all = measure();
    let mut missed = vec![];
    println!();
    for m in &all {
        let ok = m.value <= m.target;
        let target = if m.target == usize::MAX { "-".to_string() } else { format!("<= {}", m.target) };
        println!("{:>5}  {:<8} {} {}", m.value, target, if ok { " " } else { "x" }, m.name);
        if !ok {
            for d in m.detail.iter().take(12) {
                println!("               {d}");
            }
            if m.detail.len() > 12 {
                println!("               … and {} more", m.detail.len() - 12);
            }
            missed.push(m.name);
        }
    }
    assert!(missed.is_empty(), "targets missed: {missed:?}");
}
