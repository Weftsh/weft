//! Whether a build output's route matches a request: its source against the path, its methods, and its conditions
//! (decision 0150) against what the walk has of the request. A condition's pattern is compiled once; one that cannot
//! be read leaves its route out, unless the route names middleware, which then runs without it, so the middleware is
//! never stepped around. A value a pattern cannot judge in time (one a visitor chose to backtrack past its limit)
//! never makes a route match, and makes a middleware route run.

use super::{Phase, RouteEntry, query::Changes};
use crate::condition_check::{Check, Judged, bind, why};
use crate::{CanonicalPath, ConditionValue, OutputCondition, canonical_path};

pub(super) struct Compiled {
    /// Counts `handle`s: a route that does not `continue` ends its own phase only.
    pub(super) index: usize,
    pub(super) phase: Phase,
    /// `None` for a middleware route whose source could not be read: it matches every path.
    pub(super) pattern: Option<fancy_regex::Regex>,
    pub(super) has: Vec<Check>,
    pub(super) missing: Vec<Check>,
    pub(super) entry: RouteEntry,
    /// The variables its destination and headers fill, longest name first (decision 0154).
    pub(super) env: Vec<(String, String)>,
    /// Those each of its transforms fills in its arguments, in the transforms' order.
    pub(super) transform_env: Vec<Vec<(String, String)>>,
}

/// What a matching route captured: its source's groups, and what its conditions bound (decision 0152), a later
/// condition's in place of an earlier's of the same name.
pub(super) struct Captured<'t> {
    source: fancy_regex::Captures<'t, str>,
    /// What the source was matched against, which holds how the visitor wrote it.
    path: &'t CanonicalPath,
    pub(super) named: Vec<(String, String)>,
}

impl Captured<'_> {
    /// How many groups the source has, the whole match among them.
    pub(super) fn groups(&self) -> usize {
        self.source.len()
    }

    /// What the source's group `index` captured, as the visitor wrote it: nothing, when it took no part.
    pub(super) fn group(&self, index: usize) -> String {
        self.source.get(index).map(|m| self.path.as_written(m.range())).unwrap_or_default()
    }

    /// What the source's group `name` captured, the same way.
    pub(super) fn group_named(&self, name: &str) -> String {
        self.source.name(name).map(|m| self.path.as_written(m.range())).unwrap_or_default()
    }
}

/// Whether a route matches a request, and what it captured.
pub(super) enum Matched<'t> {
    No,
    Captured(Captured<'t>),
    /// A middleware route whose source could not be read, or that could not judge this request.
    Everything,
}

/// `src` as a whole-path pattern: Vercel matches it against the whole path, here in its one spelling.
pub(super) fn anchored(src: &str) -> String {
    let src = canonical_path::pattern(src);
    let start = if src.starts_with('^') { "" } else { "^" };
    let end = if src.ends_with('$') { "" } else { "$" };
    format!("{start}{src}{end}")
}

/// `entry` compiled, or `None` when a pattern it needs cannot be read. What could not be read goes in `skipped`.
pub(super) fn compiled(
    (index, phase): (usize, Phase),
    entry: &RouteEntry,
    env: &std::collections::BTreeMap<String, String>,
    skipped: &mut Vec<String>,
) -> Option<Compiled> {
    let middleware = entry.middleware.is_some();
    let pattern = crate::deploy_regex::compile(&anchored(&entry.src))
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
    let transform_env = entry.transforms.iter().map(|t| crate::route_env::listed(&t.env, env)).collect();
    let env = crate::route_env::listed(&entry.env, env);
    Some(Compiled { index, phase, pattern, has, missing, entry: entry.clone(), env, transform_env })
}

/// `condition` compiled, or the pattern that could not be read and why.
fn check(condition: &OutputCondition) -> Result<Check, (String, String)> {
    let (tests, pattern) = match &condition.value {
        None => (Vec::new(), None),
        Some(ConditionValue::Pattern(pattern)) => (Vec::new(), Some(pattern.as_str())),
        Some(ConditionValue::Where { tests, pattern }) => (tests.clone(), pattern.as_deref()),
    };
    Check::compile(condition.field, condition.key.clone(), tests, pattern)
}

/// What the request, as the walk has it, holds for `check`.
fn judge(check: &Check, changes: &Changes) -> Judged {
    check.judge(changes.seen.values(check.field(), check.key(), changes.query.as_deref()))
}

impl Compiled {
    /// Whether the route matches `path`, with the rest of the request as `changes` has it.
    pub(super) fn matched<'t>(&self, path: &'t CanonicalPath, changes: &Changes) -> Matched<'t> {
        let middleware = self.entry.middleware.is_some();
        let source = match &self.pattern {
            None => None,
            Some(pattern) => match pattern.captures(path.as_str()) {
                Ok(Some(captures)) => Some(captures),
                // It backtracked past its limit on a path a visitor chose: middleware runs, any other route is passed.
                Err(_) if middleware => None,
                Ok(None) | Err(_) => return Matched::No,
            },
        };
        let (mut named, mut unsure) = (Vec::new(), false);
        for check in &self.has {
            match judge(check, changes) {
                Judged::Holds(found) => {
                    for (name, value) in found {
                        bind(&mut named, name, value);
                    }
                }
                Judged::Not => return Matched::No,
                Judged::Unsure => unsure = true,
            }
        }
        for check in &self.missing {
            match judge(check, changes) {
                Judged::Holds(_) => return Matched::No,
                Judged::Not => {}
                Judged::Unsure => unsure = true,
            }
        }
        match source {
            _ if unsure && !middleware => Matched::No,
            Some(source) if !unsure => Matched::Captured(Captured { source, path, named }),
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
