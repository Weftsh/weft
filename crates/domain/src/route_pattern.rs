//! Route `source` patterns as Vercel reads them, and filling a `destination` from what they captured.
//!
//! Vercel compiles `source` with path-to-regexp (strict and case-sensitive) into a regular expression; this
//! does the same, so a route matches here exactly when it matches there:
//!
//! - `:name` matches one segment; `:name?` an optional one; `:name*` zero or more; `:name+` one or more.
//! - `:name(\\d+)` gives the parameter its own pattern; `(.*)` is an unnamed parameter, filled as `$1`.
//! - Everything else is literal. `{...}` groups are not supported and are refused.
//!
//! It reads the canonical path, and what it says of a path is read in the canonical spelling too (`CanonicalPath`):
//! `/caf%c3%a9` in a source is `/caf%C3%A9`.

mod work;

use std::collections::BTreeMap;

use fancy_regex::Regex;

use crate::canonical_path::{self, CanonicalPath};
use crate::filled::Filled;

pub use work::route_work;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    #[error("`{pattern}`: {problem}")]
    Invalid { pattern: String, problem: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    Named(String),
    Unnamed,
}

/// A compiled `source`.
#[derive(Debug, Clone)]
pub struct PathPattern {
    source: String,
    regex: Regex,
    keys: Vec<Key>,
}

/// What a match captured: by name, and every capture in order for `$1`, `$2`, ...
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Captures {
    pub named: BTreeMap<String, String>,
    pub positional: Vec<String>,
}

const DEFAULT_SEGMENT: &str = "[^/#?]+?";

impl PathPattern {
    pub fn parse(source: &str) -> Result<Self, PatternError> {
        let fail =
            |problem: &str| PatternError::Invalid { pattern: source.to_owned(), problem: problem.to_owned() };
        let (body, keys) = Self::expression(source)?;
        let regex = crate::deploy_regex::compile(&body).map_err(|error| match error {
            crate::deploy_regex::Refused::Unreadable(error) => fail(&format!("not a valid pattern: {error}")),
            refused => fail(&refused.to_string()),
        })?;
        if regex.captures_len() != keys.len() + 1 {
            return Err(fail("capturing groups are not allowed inside a parameter's pattern; use (?:...)"));
        }
        Ok(Self { source: source.to_owned(), regex, keys })
    }

    /// The regular expression of `source`, anchored at both ends, and the parameter each of its groups is.
    fn expression(source: &str) -> Result<(String, Vec<Key>), PatternError> {
        let fail =
            |problem: &str| PatternError::Invalid { pattern: source.to_owned(), problem: problem.to_owned() };
        let mut body = String::from("^");
        let mut keys = Vec::new();
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\\' => {
                    let escaped = chars.next().map(String::from).unwrap_or_default();
                    body.push_str(&fancy_regex::escape(&canonical_path::literal(&escaped)));
                }
                '{' | '}' => return Err(fail("`{...}` groups are not supported")),
                ':' if chars.peek().is_some_and(|n| n.is_ascii_alphanumeric() || *n == '_') => {
                    let mut name = String::new();
                    while let Some(n) = chars.next_if(|n| n.is_ascii_alphanumeric() || *n == '_') {
                        name.push(n);
                    }
                    let pattern = if chars.peek() == Some(&'(') {
                        chars.next();
                        group(&mut chars).ok_or_else(|| fail("a `(` is never closed"))?
                    } else {
                        DEFAULT_SEGMENT.to_owned()
                    };
                    keys.push(Key::Named(name));
                    push_param(&mut body, &pattern, chars.next_if(|m| matches!(m, '?' | '*' | '+')));
                }
                '(' => {
                    let pattern = group(&mut chars).ok_or_else(|| fail("a `(` is never closed"))?;
                    keys.push(Key::Unnamed);
                    push_param(&mut body, &pattern, chars.next_if(|m| matches!(m, '?' | '*' | '+')));
                }
                _ => {
                    let mut literal = String::from(c);
                    while let Some(n) = chars.next_if(|n| !matches!(n, '\\' | '{' | '}' | ':' | '(')) {
                        literal.push(n);
                    }
                    body.push_str(&fancy_regex::escape(&canonical_path::literal(&literal)));
                }
            }
        }
        body.push('$');
        Ok((body, keys))
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// The regular expression it compiled to, anchored at both ends, one capturing group per parameter.
    pub(crate) fn regex(&self) -> &str {
        self.regex.as_str()
    }

    /// Each parameter's name, in order; `None` for an unnamed one.
    pub(crate) fn names(&self) -> impl Iterator<Item = Option<&str>> {
        self.keys.iter().map(|key| match key {
            Key::Named(name) => Some(name.as_str()),
            Key::Unnamed => None,
        })
    }

    /// What `path` captured, as the visitor wrote it, or `None` if the pattern does not match it, or gives up on it (a
    /// pattern that backtracks without end on a path a visitor chose stops after a million steps).
    pub fn captures(&self, path: &CanonicalPath) -> Option<Captures> {
        let found = self.regex.captures(path.as_str()).ok().flatten()?;
        let mut captures = Captures::default();
        for (index, key) in self.keys.iter().enumerate() {
            let value = found.get(index + 1).map(|m| path.as_written(m.range())).unwrap_or_default();
            if let Key::Named(name) = key {
                captures.named.insert(name.clone(), value.clone());
            }
            captures.positional.push(value);
        }
        Some(captures)
    }
}

/// Reads a parenthesised pattern after its `(`, through the matching `)`, honouring escapes and nesting.
fn group(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> Option<String> {
    let (mut depth, mut pattern) = (1, String::new());
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                pattern.push(c);
                pattern.push(chars.next()?);
                continue;
            }
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(pattern);
                }
            }
            _ => {}
        }
        pattern.push(c);
    }
    None
}

/// Appends one parameter. With `?` or `*`, a `/` just before it is optional along with it, as in
/// path-to-regexp: `/user/:id?` matches both `/user` and `/user/7`.
fn push_param(body: &mut String, pattern: &str, modifier: Option<char>) {
    let prefix = if matches!(modifier, Some('?' | '*' | '+')) && body.ends_with('/') {
        body.pop();
        "/"
    } else {
        ""
    };
    let pattern = canonical_path::pattern(pattern);
    let repeated = format!("((?:{pattern})(?:{prefix}(?:{pattern}))*)");
    let piece = match modifier {
        Some('?') => format!("(?:{prefix}({pattern}))?"),
        Some('*') => format!("(?:{prefix}{repeated})?"),
        Some('+') => format!("{prefix}{repeated}"),
        _ => format!("({pattern})"),
    };
    body.push_str(&piece);
}

/// `destination` with `:name` and `$n` replaced by what the source captured. Unknown names stay as written,
/// so `https://api.example.com:8443/:path*` keeps its port. A modifier after a name (`:path*`) is dropped.
#[must_use]
pub fn fill(destination: &str, captures: &Captures) -> String {
    fill_with(destination, captures, &[]).into_text()
}

/// `fill`, with each `$NAME` of `env` (longest name first) replaced by its value as well (decision 0154), unless
/// the route captured a name of its own that is the same: all in one pass, so what a value brings in is never read.
pub(crate) fn fill_with(destination: &str, captures: &Captures, env: &[(String, String)]) -> Filled {
    let mut out = Filled::default();
    let mut chars = destination.char_indices().peekable();
    let is_name = |n: &(usize, char)| n.1.is_ascii_alphanumeric() || n.1 == '_';
    while let Some((at, c)) = chars.next() {
        let after = destination.get(at + c.len_utf8()..).unwrap_or_default();
        if c == ':' && chars.peek().is_some_and(is_name) {
            let mut name = String::new();
            while let Some((_, n)) = chars.next_if(is_name) {
                name.push(n);
            }
            match captures.named.get(&name) {
                Some(value) => {
                    out.push_asked(value);
                    // `*` and `+` mark a repeated name; a `?` starts the query, as when Vercel reads the
                    // destination as a URL, and marks the name optional only when nothing follows it.
                    chars.next_if(|(_, m)| matches!(m, '*' | '+'));
                    if chars.peek().is_some_and(|(_, m)| *m == '?') && chars.clone().nth(1).is_none() {
                        chars.next();
                    }
                }
                None => {
                    out.push_own(":");
                    out.push_own(&name);
                }
            }
        } else if c == '$' && chars.peek().is_some_and(|(_, d)| d.is_ascii_digit()) {
            let mut digits = String::new();
            while let Some((_, d)) = chars.next_if(|(_, d)| d.is_ascii_digit()) {
                digits.push(d);
            }
            let value = digits
                .parse::<usize>()
                .ok()
                .and_then(|n| n.checked_sub(1))
                .and_then(|i| captures.positional.get(i));
            out.push_asked(value.map_or("", String::as_str));
        } else if let Some((name, value)) =
            (c == '$').then(|| crate::route_env::variable(after, env)).flatten()
        {
            match captures.named.get(name) {
                Some(captured) => out.push_asked(captured),
                None => out.push_own(value),
            }
            // A variable's name is ASCII, a byte a character.
            for _ in 0..name.len() {
                chars.next();
            }
        } else {
            out.push_own(c.encode_utf8(&mut [0; 4]));
        }
    }
    out
}

#[cfg(test)]
#[path = "route_pattern_tests.rs"]
mod tests;
