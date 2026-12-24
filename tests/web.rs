//! The page's structure (src/web/), measured as architecture.rs measures the server's.
//! `cargo test --test web -- --nocapture` prints every measure next to its target.
//!
//! Folders, lowest first; one uses only what's in itself or below, so the features never use
//! each other: they meet through the board's functions and src/web/core/hooks.js.

#[path = "web/js.rs"]
mod js;

use js::{Source, exports, files, functions, imports, sources, used_through};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const LAYERS: &[(&str, u8)] = &[
    ("lib", 0),
    ("core", 1),
    ("ui", 2),
    ("gpu", 3),
    ("board", 4),
    ("timeline", 5),
    ("organize", 5),
    ("generate", 5),
    ("home", 5),
    ("character", 6),
    ("main.js", TOP),
    ("debug.js", TOP),
];
const TOP: u8 = 7;

const MAX_FILE: usize = 400;
const MAX_FN: usize = 60;
const MAX_LINE: usize = 160;

/// Modules that only compute: usable, and testable, without a page.
const PURE: &[&str] = &["lib/", "timeline/model.js", "timeline/group.js"];
const PAGE_WORDS: &[&str] = &["document", "window", "localStorage", "fetch", "navigator"];

/// Where requests are made: src/web/core/api.js, and what reads bytes as they come (src/web/gpu/cards.js in a worker).
const FETCHES: &[&str] = &["core/api.js", "gpu/cards.js", "timeline/stream.js", "timeline/frames.js"];

fn folder(rel: &str) -> &str {
    rel.split('/').next().unwrap()
}

fn layer(rel: &str) -> Option<u8> {
    LAYERS.iter().find(|(f, _)| *f == folder(rel)).map(|(_, l)| *l)
}

fn dead_exports(web: &[Source], others: &[Source]) -> Vec<String> {
    let mut used: BTreeSet<(String, String)> = BTreeSet::new();
    for s in web.iter().chain(others) {
        for i in imports(s) {
            used.extend(used_through(s, &i.from).into_iter().chain(i.names).map(|n| (i.from.clone(), n)));
        }
    }
    let dead = web.iter().flat_map(|s| exports(s).into_iter().map(|n| (s.rel.clone(), n))).filter(|e| !used.contains(e));
    dead.map(|(file, name)| format!("{file}: {name}")).collect()
}

fn cycles(graph: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let reach = |from: &String| {
        let (mut seen, mut next) = (BTreeSet::new(), vec![from.clone()]);
        while let Some(f) = next.pop() {
            for to in graph.get(&f).into_iter().flatten() {
                if seen.insert(to.clone()) { next.push(to.clone()); }
            }
        }
        seen
    };
    let all: BTreeMap<&String, BTreeSet<String>> = graph.keys().map(|k| (k, reach(k))).collect();
    let (mut out, mut done) = (vec![], BTreeSet::new());
    for (f, r) in &all {
        if r.contains(*f) && !done.contains(*f) {
            let group: Vec<&String> = all.iter().filter(|(g, gr)| r.contains(**g) && gr.contains(*f)).map(|(g, _)| *g).collect();
            done.extend(group.iter().map(|g| (*g).clone()));
            out.push(group.into_iter().cloned().collect::<Vec<_>>().join(" <-> "));
        }
    }
    out
}

fn has_word(line: &str, word: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    line.match_indices(word).any(|(i, _)| {
        let (before, after) = (line[..i].chars().last(), line[i + word.len()..].chars().next());
        !before.is_some_and(|c| part(c) || c == '.') && !after.is_some_and(|c| part(c) || c == ':')
    })
}

fn lines_where(s: &Source, f: impl Fn(&str) -> bool) -> Vec<String> {
    let told = |(n, l): (usize, &str)| format!("{}:{}  {}", s.rel, n + 1, l.trim().chars().take(90).collect::<String>());
    s.code.lines().enumerate().filter(|(_, l)| f(l)).map(told).collect()
}

fn long_lines(s: &Source) -> Vec<String> {
    let lines = s.raw.lines().map(|l| l.chars().count()).enumerate();
    lines.filter(|(_, long)| *long > MAX_LINE).map(|(n, long)| format!("{}:{} ({long} characters)", s.rel, n + 1)).collect()
}

/// Files a comment names (`stream.js`, `src/web/ui/dom.js`) that aren't in the repository.
fn dead_paths(s: &Source, all: &[String]) -> Vec<String> {
    let mut out = vec![];
    for (n, (raw, code)) in s.raw.lines().zip(s.code.lines()).enumerate() {
        let Some(at) = ["//", "/*", " * ", "<!--"].iter().filter_map(|m| raw.find(m)).min() else { continue };
        let in_code = !code.chars().skip(raw[..at].chars().count()).take(2).all(char::is_whitespace);
        if in_code && !raw[at..].starts_with("<!--") {
            continue;
        }
        for word in raw[at..].split(|c: char| !(c.is_alphanumeric() || "./_-".contains(c))) {
            let word = word.trim_matches(['.', '/', '-']);
            let is_file = [".js", ".rs", ".css", ".html", ".md"].iter().any(|x| word.len() > x.len() && word.ends_with(x));
            if is_file && !all.iter().any(|f| f == word || f.ends_with(&format!("/{word}"))) {
                out.push(format!("{}:{} names {word}", s.rel, n + 1));
            }
        }
    }
    out
}

fn repository(repo: &Path) -> Vec<String> {
    let mut found = vec![];
    for (dir, ext) in ["src", "tests", "benches", "evals"].iter().flat_map(|d| ["js", "rs", "css", "html", "md"].map(|x| (d, x))) {
        files(&repo.join(dir), ext, &mut found);
    }
    let rel = |p: &Path| p.strip_prefix(repo).unwrap().to_string_lossy().replace('\\', "/");
    found.iter().map(|p| rel(p)).chain(["INVARIANTS.md", "CLAUDE.md", "build.rs"].map(String::from)).collect()
}

/// `x._name`: the page's own. (`window.__name` is what a test puts there itself.)
fn private_field(line: &str) -> bool {
    line.match_indices("._").any(|(i, _)| line[i + 2..].starts_with(|c: char| c.is_alphabetic()))
}

struct Measure {
    name: &'static str,
    missed: Vec<String>,
}

fn layers(web: &[Source]) -> Vec<Measure> {
    let (mut graph, mut upward, mut unplaced) = (BTreeMap::<String, BTreeSet<String>>::new(), vec![], vec![]);
    for s in web {
        let own = layer(&s.rel);
        if own.is_none() {
            unplaced.push(s.rel.clone());
        }
        let used: BTreeSet<String> = imports(s).into_iter().map(|i| i.from).collect();
        let above = used.iter().filter(|u| own != Some(TOP) && folder(&s.rel) != folder(u) && layer(u) >= own);
        upward.extend(above.map(|u| format!("{} uses {u}", s.rel)));
        graph.insert(s.rel.clone(), used);
    }
    vec![
        Measure { name: "files in no layer", missed: unplaced },
        Measure { name: "imports from the same or a higher layer", missed: upward },
        Measure { name: "import cycles", missed: cycles(&graph) },
    ]
}

fn sizes(web: &[Source], css: &[Source], tests: &[Source]) -> Vec<Measure> {
    let lines = |s: &Source| s.raw.lines().count();
    let files = web.iter().chain(css).filter(|s| lines(s) > MAX_FILE).map(|s| format!("{} ({} lines)", s.rel, lines(s))).collect();
    let mut long: Vec<(String, usize)> = web.iter().flat_map(functions).filter(|f| f.1 > MAX_FN).collect();
    long.sort_by_key(|f| std::cmp::Reverse(f.1));
    vec![
        Measure { name: "files over 400 lines", missed: files },
        Measure { name: "functions over 60 lines", missed: long.into_iter().map(|(name, n)| format!("{name} ({n} lines)")).collect() },
        Measure { name: "lines over 160 characters, tests included", missed: web.iter().chain(tests).flat_map(long_lines).collect() },
    ]
}

fn measure() -> Vec<Measure> {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let [web, css, html] = ["js", "css", "html"].map(|x| sources(&repo.join("src/web"), x));
    let tests = sources(&repo.join("tests"), "js");
    let pure = web.iter().filter(|s| PURE.iter().any(|p| s.rel.starts_with(p)));
    let quiet = web.iter().filter(|s| !FETCHES.contains(&s.rel.as_str()));
    let in_page = tests.iter().filter(|s| s.rel.starts_with("ui/"));
    let (known, linked) = (repository(repo), &html[0].raw);
    let mut all = layers(&web);
    all.extend(sizes(&web, &css, &tests));
    all.extend([
        Measure {
            name: "page use in modules that only compute",
            missed: pure.flat_map(|s| lines_where(s, |l| PAGE_WORDS.iter().any(|w| has_word(l, w)))).collect(),
        },
        Measure {
            name: "requests made outside the modules for them",
            missed: quiet.flat_map(|s| lines_where(s, |l| has_word(l, "fetch"))).collect(),
        },
        Measure { name: "exports nothing imports", missed: dead_exports(&web, &tests) },
        Measure {
            name: "browser tests reaching into the page's private fields",
            missed: in_page.flat_map(|s| lines_where(s, private_field)).collect(),
        },
        Measure {
            name: "files named in comments that aren't there",
            missed: web.iter().chain(&css).chain(&html).chain(&tests).flat_map(|s| dead_paths(s, &known)).collect(),
        },
        Measure {
            name: "stylesheets the page doesn't link",
            missed: css.iter().filter(|s| !linked.contains(&format!("\"/{}\"", s.rel))).map(|s| s.rel.clone()).collect(),
        },
    ]);
    all
}

#[test]
fn the_page_keeps_its_structure() {
    let all = measure();
    for m in &all {
        println!("{:>4}  (target 0)  {}", m.missed.len(), m.name);
        for d in m.missed.iter().take(60) {
            println!("        {d}");
        }
    }
    let missed: Vec<_> = all.iter().filter(|m| !m.missed.is_empty()).map(|m| m.name).collect();
    assert!(missed.is_empty(), "over target: {}", missed.join("; "));
}
