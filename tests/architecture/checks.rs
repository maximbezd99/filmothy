use super::Source;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const MAX_PARAMS: usize = 6;
pub const MAX_LINE: usize = 160;

/// What `let _ =` may throw away in app/ and media/, and why that's fine.
const DISCARDS: &[(&str, &str)] = &[
    ("remove_file(", "tidying up: a file already gone is as good"),
    ("remove_dir_all(", "tidying up: a folder already gone is as good"),
    (".kill()", "stopping an ffmpeg that may have ended by itself"),
    (".wait()", "reaping an ffmpeg that may have been reaped"),
    ("try_send(", "a spare buffer handed back: with enough spares, it's let go of"),
    (".stop.send(", "telling a stream to stop: one that's ended needn't be told"),
    ("writer.join()", "stopping: what the writer made of it doesn't matter any more"),
    ("timeout(", "waiting at most so long: time running out is an answer too"),
    ("w.watch(", "a board's folder of files not there yet isn't watched; the board's own folder is"),
    ("self.write(", "what the folder holds, for a board that may have been closed meanwhile"),
];

/// Pub types that share a name, and why that's fine.
const SAME_NAMES: &[(&str, &str)] = &[];

const ROOTS: &[&str] = &["src", "tests", "benches", "evals"];

/// After a `"`, `//` may be inside a string.
fn comment(line: &str) -> Option<&str> {
    let i = line.find("//")?;
    (!line[..i].contains('"')).then(|| &line[i..])
}

fn missing_paths(text: &str, dir: &Path, repo: &Path) -> Vec<String> {
    let mut out = vec![];
    for word in text.split(|c: char| c.is_whitespace() || "()`,;'\"[]".contains(c)) {
        let word = word.trim_end_matches(['.', ':']);
        let file_like = [".rs", ".js", ".md", ".html", ".css", ".toml"].iter().any(|x| word.ends_with(x));
        let rooted = ROOTS.iter().any(|r| word.starts_with(&format!("{r}/")));
        if word.contains(['<', '{', '*', '$']) || word.starts_with(['/', '.']) || word.contains("://") || !(file_like || rooted) {
            continue;
        }
        let found = if word.contains('/') {
            [repo.join(word), repo.join("src/server").join(word), dir.join(word)].iter().any(|p| p.exists())
        } else {
            anywhere(repo, word)
        };
        if !found {
            out.push(word.to_string());
        }
    }
    out
}

fn anywhere(repo: &Path, name: &str) -> bool {
    fn walk(d: &Path, name: &str) -> bool {
        std::fs::read_dir(d).into_iter().flatten().flatten().any(|e| {
            let p = e.path();
            let skip = p.file_name().is_some_and(|n| n == "node_modules" || n == "target" || n.to_string_lossy().starts_with('.'));
            !skip && (p.file_name().is_some_and(|n| n == name) || p.is_dir() && walk(&p, name))
        })
    }
    walk(repo, name)
}

pub fn dead_paths<'a>(src: impl Iterator<Item = &'a Source>, repo: &Path) -> Vec<String> {
    let mut out = vec![];
    for s in src {
        let dir = repo.join("src/server").join(&s.rel).parent().unwrap().to_path_buf();
        for (n, l) in s.raw.lines().enumerate() {
            for p in comment(l).map(|c| missing_paths(c, &dir, repo)).unwrap_or_default() {
                out.push(format!("{}:{} names {p}", s.rel, n + 1));
            }
        }
    }
    for doc in ["CLAUDE.md", "INVARIANTS.md"] {
        let text = std::fs::read_to_string(repo.join(doc)).unwrap_or_default();
        for (n, l) in text.lines().enumerate() {
            for p in missing_paths(l, repo, repo) {
                out.push(format!("{doc}:{} names {p}", n + 1));
            }
        }
    }
    out
}

fn module_of(rel: &str) -> Vec<String> {
    let mut parts: Vec<String> = rel.trim_end_matches(".rs").split('/').map(String::from).collect();
    if parts.last().is_some_and(|p| p == "mod") {
        parts.pop();
    }
    parts
}

/// `use super::{a::x, b}` names a::x and b.
fn paths_named(s: &Source, module: &[String]) -> Vec<Vec<String>> {
    let up = module[..module.len().saturating_sub(1)].to_vec();
    let text = &s.text;
    let mut out = vec![];
    for (at, _) in text.match_indices("crate::").chain(text.match_indices("super::")) {
        if text[..at].chars().last().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':') {
            continue;
        }
        let base = if text[at..].starts_with("crate::") { vec![] } else { up.clone() };
        expand(&text[at + 7..], base, &mut out);
    }
    out
}

fn expand(text: &str, base: Vec<String>, out: &mut Vec<Vec<String>>) {
    let mut path = base;
    let mut rest = text;
    loop {
        let word: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if word.is_empty() {
            break;
        }
        rest = &rest[word.len()..];
        if word == "super" {
            path.pop();
        } else if word != "self" {
            path.push(word);
        }
        if let Some(r) = rest.strip_prefix("::") {
            rest = r;
            if let Some(group) = rest.strip_prefix('{') {
                for item in top_level_items(group) {
                    expand(item.trim(), path.clone(), out);
                }
                return;
            }
        } else {
            break;
        }
    }
    out.push(path);
}

fn top_level_items(group: &str) -> Vec<&str> {
    let (mut depth, mut start, mut items) = (0, 0, vec![]);
    for (i, c) in group.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                items.push(&group[start..i]);
                return items;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                items.push(&group[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items
}

/// `a/b/c` using `a/d/e` is a/b using a/d. A parent and its own parts may use each other.
pub fn inner_graph(src: &[Source]) -> BTreeMap<String, BTreeSet<String>> {
    let modules: BTreeSet<Vec<String>> = src.iter().map(|s| module_of(&s.rel)).collect();
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for s in src {
        let from = module_of(&s.rel);
        for named in paths_named(s, &from) {
            let to = (0..=named.len()).rev().map(|k| named[..k].to_vec()).find(|p| modules.contains(p)).unwrap_or_default();
            let k = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
            if k == 0 || k == from.len() || k == to.len() {
                continue;
            }
            let (a, b) = (from[..=k].join("/"), to[..=k].join("/"));
            graph.entry(a).or_default().insert(b.clone());
            graph.entry(b).or_default();
        }
    }
    graph
}

pub fn reaching_up(src: &[Source]) -> Vec<String> {
    lines_where(src, |l| l.contains("super::super::"))
}

pub fn many_params(src: &[Source]) -> Vec<String> {
    let mut out = vec![];
    for s in src {
        for (n, l) in s.text.lines().enumerate() {
            if l.contains("too_many_arguments") {
                out.push(format!("{}:{} allows too many arguments", s.rel, n + 1));
            }
        }
        let t = &s.text;
        for (at, _) in t.match_indices("fn ") {
            if at > 0 && t[..at].chars().last().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let name: String = t[at + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            let Some(list) = after_generics(&t[at + 3 + name.len()..]).and_then(|r| r.strip_prefix('(')) else { continue };
            let count = params(list);
            if count > MAX_PARAMS {
                out.push(format!("{}:{} {name} takes {count}", s.rel, t[..at].matches('\n').count() + 1));
            }
        }
    }
    out
}

fn after_generics(rest: &str) -> Option<&str> {
    let Some(inner) = rest.strip_prefix('<') else { return Some(rest) };
    let mut depth = 1;
    let mut prev = ' ';
    for (i, c) in inner.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if prev != '-' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&inner[i + 1..]);
                }
            }
            _ => {}
        }
        prev = c;
    }
    None
}

/// `list`: the text after `(`. `self` isn't counted.
fn params(list: &str) -> usize {
    let (mut depth, mut count, mut any, mut first) = (0i32, 0, false, String::new());
    let mut chars = list.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '-' if chars.peek() == Some(&'>') => { chars.next(); }
            '(' | '[' | '<' | '{' => depth += 1,
            ')' if depth == 0 => break,
            ')' | ']' | '>' | '}' => depth -= 1,
            ',' if depth == 0 => { count += 1; any = false; continue }
            c if !c.is_whitespace() => any = true,
            _ => {}
        }
        if count == 0 {
            first.push(c);
        }
    }
    let total = count + usize::from(any);
    let first = first.trim();
    let takes_self = ["self", "&self", "&mut self", "mut self", "self:"].iter().any(|p| first.starts_with(p));
    total - usize::from(takes_self && total > 0)
}

pub fn long_lines<'a>(src: impl Iterator<Item = &'a Source>) -> Vec<String> {
    // An MCP argument's doc is what assistants read, line breaks and all.
    let read_by_assistants = |s: &Source, l: &str| s.rel.starts_with("mcp/args/") && l.trim_start().starts_with("///");
    src.flat_map(|s| s.raw.lines().enumerate().map(move |(n, l)| (s, n, l)))
        .filter(|(s, _, l)| l.chars().count() > MAX_LINE && !read_by_assistants(s, l))
        .map(|(s, n, l)| format!("{}:{} ({} characters)", s.rel, n + 1, l.chars().count()))
        .collect()
}

pub fn thrown_away(src: &[Source]) -> Vec<String> {
    src.iter().filter(|s| s.module == "app" || s.module == "media")
        .flat_map(|s| s.text.lines().enumerate()
            .filter(|(_, l)| l.contains("let _ =") && !DISCARDS.iter().any(|(p, _)| l.contains(p)))
            .map(move |(n, l)| format!("{}:{}  {}", s.rel, n + 1, l.trim())))
        .collect()
}

/// file:line of every line of code that fits.
pub fn lines_where<'a>(src: impl IntoIterator<Item = &'a Source>, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let found = src.into_iter().flat_map(|s| s.text.lines().enumerate().map(move |(n, l)| (s, n, l)));
    found.filter(|(_, _, l)| fits(l)).map(|(s, n, _)| format!("{}:{}", s.rel, n + 1)).collect()
}

/// The name a line gives a type others can use.
fn type_named(line: &str) -> Option<&str> {
    let shown = line.trim_start().strip_prefix("pub")?;
    let rest = ["(crate) ", "(super) ", " "].iter().find_map(|p| shown.strip_prefix(p))?;
    let name = ["struct ", "enum ", "trait ", "type "].iter().find_map(|p| rest.strip_prefix(p))?;
    name.split(|c: char| !(c.is_alphanumeric() || c == '_')).next()
}

pub fn same_names(src: &[Source]) -> Vec<String> {
    let mut seen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for s in src {
        for name in s.text.lines().filter_map(type_named) {
            seen.entry(name.to_string()).or_default().push(s.rel.clone());
        }
    }
    seen.into_iter().filter(|(n, at)| at.len() > 1 && !SAME_NAMES.iter().any(|(m, _)| m == n)).map(|(n, at)| format!("{n}: {}", at.join(", "))).collect()
}
