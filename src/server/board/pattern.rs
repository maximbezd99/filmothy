//! Regular expressions, as assistants write them.

use crate::error::{Error, Result};
use fancy_regex::{CompileError, Regex, RegexBuilder};
use std::time::{Duration, Instant};

/// Some patterns would keep the board busy for hours: how far a match is looked for in one text, and how long in all of them.
const STEPS: usize = 100_000;
const PATIENCE: Duration = Duration::from_secs(2);

/// For one request: its time runs from when it's made.
pub struct Pattern {
    regex: Regex,
    until: Instant,
}

impl Pattern {
    pub fn new(pattern: &str, any_case: bool) -> Result<Pattern> {
        match RegexBuilder::new(pattern).case_insensitive(any_case).multi_line(true).backtrack_limit(STEPS).build() {
            Ok(regex) => Ok(Pattern { regex, until: Instant::now() + PATIENCE }),
            Err(e) => Err(Error::invalid(format!("the pattern `{pattern}` isn't a regular expression that can be used: {}", said_wrong(&e)))),
        }
    }

    pub fn is_in(&self, text: &str) -> Result<bool> {
        self.in_time(self.regex.is_match(text))
    }

    pub fn count(&self, text: &str) -> Result<usize> {
        self.in_time(self.regex.find_iter(text).try_fold(0, |n, m| m.map(|_| n + 1)))
    }

    /// `with` may say `${1}` or `${name}` for a group.
    pub fn replace(&self, text: &str, with: &str) -> Result<String> {
        self.in_time(self.regex.try_replacen(text, 0, with).map(|t| t.into_owned()))
    }

    /// `0` for the whole, then each by its number, and by its name if it has one.
    pub fn groups(&self) -> Vec<String> {
        self.regex.capture_names().enumerate().flat_map(|(n, name)| [Some(n.to_string()), name.map(str::to_string)]).flatten().collect()
    }

    pub fn as_str(&self) -> &str {
        self.regex.as_str()
    }

    fn in_time<T>(&self, found: fancy_regex::Result<T>) -> Result<T> {
        found.ok().filter(|_| Instant::now() < self.until)
            .ok_or_else(|| Error::invalid(format!("the pattern `{}` takes too long to look for: a simpler one is needed", self.as_str())))
    }
}

fn said_wrong(e: &fancy_regex::Error) -> String {
    let whole = match e {
        fancy_regex::Error::CompileError(c) => match &**c {
            CompileError::InnerError(inner) => inner.syntax_error().map(|s| s.to_string()),
            _ => None,
        },
        _ => None,
    }.unwrap_or_else(|| e.to_string());
    whole.lines().last().unwrap_or_default().trim_start_matches("error: ").to_string()
}
