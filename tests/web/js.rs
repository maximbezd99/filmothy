//! Reads JavaScript well enough to measure it: comments and strings blanked, imports, exports, functions.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub struct Source {
    pub rel: String,
    pub raw: String,
    /// Comments, and the insides of strings and regular expressions, blanked out; lines kept.
    pub code: String,
}

pub fn files(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "node_modules" && n != "out") {
                files(&p, ext, out);
            }
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
}

pub fn sources(root: &Path, ext: &str) -> Vec<Source> {
    let mut found = vec![];
    files(root, ext, &mut found);
    found.sort();
    found.into_iter().map(|p| {
        let raw = fs::read_to_string(&p).unwrap();
        Source { rel: p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), code: blanked(&raw), raw }
    }).collect()
}

fn last_word(text: &str) -> &str {
    text.rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("")
}

/// Whether a `/` after `before` starts a regular expression (it divides after a value).
fn starts_regex(before: &str) -> bool {
    let t = before.trim_end();
    let Some(c) = t.chars().last() else { return true };
    if c.is_alphanumeric() || c == '_' || c == '$' {
        return matches!(last_word(t), "return" | "typeof" | "case" | "in" | "of");
    }
    !matches!(c, ')' | ']' | '}' | '"' | '\'' | '`')
}

fn blanked(text: &str) -> String {
    let s: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    // The braces open inside each template literal's `${…}`.
    let mut templates: Vec<usize> = vec![];
    let mut i = 0;
    let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
    while i < s.len() {
        let (c, next) = (s[i], s.get(i + 1).copied().unwrap_or(' '));
        let end = match c {
            '/' if next == '/' => (i..s.len()).find(|k| s[*k] == '\n').unwrap_or(s.len()),
            '/' if next == '*' => (i + 3..s.len()).find(|k| s[*k] == '/' && s[*k - 1] == '*').map_or(s.len(), |k| k + 1),
            '/' if starts_regex(&out) => {
                let (mut k, mut class) = (i + 1, false);
                while k < s.len() && s[k] != '\n' && (class || s[k] != '/') {
                    match s[k] { '\\' => k += 1, '[' => class = true, ']' => class = false, _ => {} }
                    k += 1;
                }
                out.push('"');
                out.extend(std::iter::repeat_n(' ', k.min(s.len()).saturating_sub(i + 1)));
                out.push('"');
                i = k + 1;
                continue;
            }
            '"' | '\'' => {
                let mut k = i + 1;
                while k < s.len() && s[k] != c { k += if s[k] == '\\' { 2 } else { 1 }; }
                out.push(c);
                out.extend(s[(i + 1).min(s.len())..k.min(s.len())].iter().map(|c| blank(*c)));
                out.push(c);
                i = k + 1;
                continue;
            }
            '`' => { i = template(&s, i + 1, &mut out, &mut templates); continue; }
            '{' => { if let Some(d) = templates.last_mut() { *d += 1; } out.push(c); i += 1; continue; }
            '}' if templates.last() == Some(&0) => {
                templates.pop();
                out.push(' ');
                i = template(&s, i + 1, &mut out, &mut templates);
                continue;
            }
            '}' => { if let Some(d) = templates.last_mut() { *d -= 1; } out.push(c); i += 1; continue; }
            _ => { out.push(c); i += 1; continue; }
        };
        out.extend(s[i..end].iter().map(|c| blank(*c)));
        i = end;
    }
    out
}

/// Blanks a template literal's text from `i` to its end, or to its next `${`. -> where to go on.
fn template(s: &[char], mut i: usize, out: &mut String, open: &mut Vec<usize>) -> usize {
    out.push(' ');
    while i < s.len() {
        match s[i] {
            '`' => { out.push(' '); return i + 1; }
            '\\' => { out.push_str("  "); i += 2; }
            '$' if s.get(i + 1) == Some(&'{') => { open.push(0); out.push_str("  "); return i + 2; }
            c => { out.push(if c == '\n' { '\n' } else { ' ' }); i += 1; }
        }
    }
    i
}

pub struct Import {
    pub from: String,
    pub names: Vec<String>,
}

/// What a file imports or re-exports, with the paths as they're in src/web/.
pub fn imports(s: &Source) -> Vec<Import> {
    let mut out = vec![];
    let mut at = 0;
    for (raw, code) in s.raw.split_inclusive('\n').zip(s.code.split_inclusive('\n')) {
        let is_static = ["import ", "export {", "export *"].iter().any(|k| code.starts_with(k));
        let dynamic = || code.find("import(").map(|i| at + raw.char_indices().nth(code[..i].chars().count()).unwrap().0);
        let from = if is_static { Some(at) } else { dynamic() };
        at += raw.len();
        let Some(from) = from else { continue };
        let statement = s.raw[from..].split(';').next().unwrap();
        let Some(path) = statement.rsplit(['\'', '"']).nth(1).filter(|p| p.starts_with('.')) else { continue };
        let names = match (statement.find('{'), statement.find('}')) {
            (Some(a), Some(b)) if is_static && a < b => {
                let named = statement[a + 1..b].split(',').map(|n| n.trim().split(" as ").next().unwrap().trim());
                named.filter(|n| !n.is_empty()).map(String::from).collect()
            }
            _ => vec!["*".to_string()],
        };
        out.push(Import { from: resolve(&s.rel, path), names });
    }
    out
}

fn resolve(rel: &str, spec: &str) -> String {
    let mut parts: Vec<&str> = rel.split('/').collect();
    parts.pop();
    for p in spec.split('/') {
        match p { "." => {} ".." => { parts.pop(); } p => parts.push(p) }
    }
    parts.join("/")
}

/// `ns.name` for each `import * as ns` of `from` in `s`.
pub fn used_through(s: &Source, from: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in s.raw.lines().filter(|l| l.starts_with("import * as ")) {
        let ns = l["import * as ".len()..].split_whitespace().next().unwrap();
        let spec = l.split(['\'', '"']).nth(1).unwrap_or("");
        if resolve(&s.rel, spec) == from {
            for (i, _) in s.code.match_indices(&format!("{ns}.")) {
                out.insert(s.code[i + ns.len() + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect());
            }
        }
    }
    out
}

pub fn exports(s: &Source) -> Vec<String> {
    let mut out = vec![];
    for l in s.code.lines() {
        let Some(rest) = l.strip_prefix("export ") else { continue };
        let rest = rest.trim_start_matches("async ").trim_start_matches("default ");
        let Some(rest) = ["function* ", "function ", "class ", "const ", "let "].iter().find_map(|k| rest.strip_prefix(k)) else { continue };
        out.push(rest.trim_start_matches(['*', ' ']).chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$').collect());
    }
    out
}

/// Lines of each function with a body in braces, closures and methods included.
pub fn functions(s: &Source) -> Vec<(String, usize)> {
    let c: Vec<char> = s.code.chars().collect();
    let mut out = vec![];
    let mut open: Vec<(bool, usize, String)> = vec![];
    let mut line = 1;
    for (i, ch) in c.iter().enumerate() {
        match ch {
            '\n' => line += 1,
            '{' => {
                let from = c[..i].iter().rposition(|x| matches!(x, ';' | '}')).map_or(0, |p| p + 1);
                let before: String = c[from.max(i.saturating_sub(400))..i].iter().collect();
                let head = before.trim_end();
                let is_fn = head.ends_with("=>") || head.ends_with(')') && !control(head);
                let name = head.trim_start().lines().last().unwrap_or("").trim().chars().take(60).collect();
                open.push((is_fn, line, name));
            }
            '}' => if let Some((true, from, name)) = open.pop() { out.push((format!("{}:{from}  {name}", s.rel), line - from + 1)); },
            _ => {}
        }
    }
    out
}

/// Whether the `(…)` a block follows is a statement's (`if (…) {`), not a function's.
fn control(head: &str) -> bool {
    let mut depth = 0;
    for (i, c) in head.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return matches!(last_word(head[..i].trim_end()), "if" | "for" | "while" | "switch" | "catch" | "await" | "with");
                }
            }
            _ => {}
        }
    }
    false
}

