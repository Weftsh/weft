//! Whether a build output's route matches a request: its source against the path, its methods, and its conditions
//! (decision 0150) against what the walk has of the request. A condition's pattern is compiled once; one that cannot
//! be read leaves its route out, unless the route names middleware, which then runs without it, so the middleware is
//! never stepped around. A value a pattern cannot judge in time (one a visitor chose to backtrack past its limit)
//! never makes a route match, and makes a middleware route run.

use super::{Phase, RouteEntry, query::Changes};
use crate::{ConditionField, ConditionValue, KeyTest, OutputCondition};

pub(super) struct Compiled {
    /// Counts `handle`s: a route that does not `continue` ends its own phase only.
    pub(super) index: usize,
    pub(super) phase: Phase,
    /// `None` for a middleware route whose source could not be read: it matches every path.
    pub(super) pattern: Option<fancy_regex::Regex>,
    pub(super) has: Vec<Check>,
    pub(super) missing: Vec<Check>,
    pub(super) entry: RouteEntry,
}

/// What a matching route captured: its source's groups, and the named groups of the conditions' values that held.
pub(super) struct Captured<'t> {
    pub(super) source: fancy_regex::Captures<'t, str>,
    pub(super) named: Vec<(String, String)>,
}

/// Whether a route matches a request, and what it captured.
pub(super) enum Matched<'t> {
    No,
    Captured(Captured<'t>),
    /// A middleware route whose source could not be read, or that could not judge this request.
    Everything,
}

/// A condition, its pattern compiled.
pub(super) struct Check {
    field: ConditionField,
    key: Option<String>,
    tests: Vec<KeyTest>,
    pattern: Option<fancy_regex::Regex>,
}

/// What a condition says of a request.
enum Judged {
    Holds(Vec<(String, String)>),
    Not,
    /// A pattern backtracked past its limit on a value of the request.
    Unsure,
}

/// `src` as a whole-path pattern: Vercel matches it against the whole path.
pub(super) fn anchored(src: &str) -> String {
    let start = if src.starts_with('^') { "" } else { "^" };
    let end = if src.ends_with('$') { "" } else { "$" };
    format!("{start}{src}{end}")
}

/// Why a pattern could not be read, in the compiler's last line, without the position it names: that counts the
/// anchoring the router adds, not the pattern as the deploy wrote it.
fn why(error: &fancy_regex::Error) -> String {
    let error = error.to_string();
    let last = error.lines().last().unwrap_or("not a pattern it reads").trim();
    last.split_once(": ")
        .filter(|(head, _)| head.starts_with("Parsing error at position"))
        .map_or(last, |(_, why)| why)
        .to_owned()
}

/// `entry` compiled, or `None` when a pattern it needs cannot be read. What could not be read goes in `skipped`.
pub(super) fn compiled(
    (index, phase): (usize, Phase),
    entry: &RouteEntry,
    skipped: &mut Vec<String>,
) -> Option<Compiled> {
    let middleware = entry.middleware.is_some();
    let pattern = fancy_regex::Regex::new(&anchored(&entry.src))
        .map_err(|error| {
            let runs = if middleware { ", so its middleware runs on every path" } else { "" };
            skipped.push(format!("`{}` ({}){runs}", entry.src, why(&error)));
        })
        .ok();
    if pattern.is_none() && !middleware {
        return None;
    }
    let mut checks = |conditions: &[OutputCondition]| {
        let mut checks = Vec::new();
        for condition in conditions {
            match check(condition) {
                Ok(check) => checks.push(check),
                Err((pattern, why)) => {
                    let runs = if middleware { ", so its middleware runs without it" } else { "" };
                    skipped.push(format!("`{pattern}` of a condition of `{}` ({why}){runs}", entry.src));
                    if !middleware {
                        return None;
                    }
                }
            }
        }
        Some(checks)
    };
    let (has, missing) = (checks(&entry.has)?, checks(&entry.missing)?);
    Some(Compiled { index, phase, pattern, has, missing, entry: entry.clone() })
}

/// `condition` compiled, or the pattern that could not be read and why.
fn check(condition: &OutputCondition) -> Result<Check, (String, String)> {
    let (tests, pattern) = match &condition.value {
        None => (Vec::new(), None),
        Some(ConditionValue::Pattern(pattern)) => (Vec::new(), Some(pattern)),
        Some(ConditionValue::Where { tests, pattern }) => (tests.clone(), pattern.as_ref()),
    };
    let compile = |pattern: &String| {
        fancy_regex::Regex::new(&format!("^(?:{pattern})$")).map_err(|error| (pattern.clone(), why(&error)))
    };
    let pattern = pattern.map(compile).transpose()?;
    Ok(Check { field: condition.field, key: condition.key.clone(), tests, pattern })
}

impl Check {
    fn judge(&self, changes: &Changes) -> Judged {
        let values = changes.seen.values(self.field, self.key.as_deref(), changes.query.as_deref());
        let any_case = self.field == ConditionField::Host;
        let mut unsure = false;
        for value in values {
            if !self.tests.iter().all(|test| test.passes(&value, any_case)) {
                continue;
            }
            let Some(pattern) = &self.pattern else { return Judged::Holds(Vec::new()) };
            match pattern.captures(&value) {
                Ok(Some(captures)) => {
                    let named = pattern
                        .capture_names()
                        .flatten()
                        .filter_map(|name| Some((name.to_owned(), captures.name(name)?.as_str().to_owned())));
                    return Judged::Holds(named.collect());
                }
                Ok(None) => {}
                Err(_) => unsure = true,
            }
        }
        if unsure { Judged::Unsure } else { Judged::Not }
    }
}

impl Compiled {
    /// Whether the route matches `path`, with the rest of the request as `changes` has it.
    pub(super) fn matched<'t>(&self, path: &'t str, changes: &Changes) -> Matched<'t> {
        let middleware = self.entry.middleware.is_some();
        let source = match &self.pattern {
            None => None,
            Some(pattern) => match pattern.captures(path) {
                Ok(Some(captures)) => Some(captures),
                // It backtracked past its limit on a path a visitor chose: middleware runs, any other route is passed.
                Err(_) if middleware => None,
                Ok(None) | Err(_) => return Matched::No,
            },
        };
        let (mut named, mut unsure) = (Vec::new(), false);
        for check in &self.has {
            match check.judge(changes) {
                Judged::Holds(found) => named.extend(found),
                Judged::Not => return Matched::No,
                Judged::Unsure => unsure = true,
            }
        }
        for check in &self.missing {
            match check.judge(changes) {
                Judged::Holds(_) => return Matched::No,
                Judged::Not => {}
                Judged::Unsure => unsure = true,
            }
        }
        match source {
            _ if unsure && !middleware => Matched::No,
            Some(source) if !unsure => Matched::Captured(Captured { source, named }),
            _ => Matched::Everything,
        }
    }

    pub(super) fn allows(&self, method: &str) -> bool {
        self.entry.methods.is_empty() || self.entry.methods.iter().any(|m| m == method)
    }
}

#[cfg(test)]
#[path = "build_output_check_tests.rs"]
mod tests;
