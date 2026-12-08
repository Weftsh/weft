//! One route condition judged against the values a request holds for it (decisions 0150 and 0151), for a build
//! output's routes and vercel.json's alike: every test passed, and the pattern, if any, matched by the whole value. A
//! condition's pattern is compiled once. A value a pattern cannot judge in time (one a visitor chose to backtrack past
//! its limit) is neither a match nor a miss: the caller never lets it make a route apply, under `has` or `missing`.

use crate::{ConditionField, KeyTest};

/// A condition, its pattern compiled.
#[derive(Debug, Clone)]
pub(crate) struct Check {
    field: ConditionField,
    key: Option<String>,
    tests: Vec<KeyTest>,
    pattern: Option<fancy_regex::Regex>,
}

/// What a condition says of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Judged {
    /// It holds, with the named groups its pattern captured.
    Holds(Vec<(String, String)>),
    Not,
    /// A pattern backtracked past its limit on a value of the request.
    Unsure,
}

impl Check {
    /// `pattern`, if any, compiled to match a whole value; or the pattern that could not be read and why.
    pub(crate) fn compile(
        field: ConditionField,
        key: Option<String>,
        tests: Vec<KeyTest>,
        pattern: Option<&str>,
    ) -> Result<Self, (String, String)> {
        let compile = |pattern: &str| {
            fancy_regex::Regex::new(&format!("^(?:{pattern})$"))
                .map_err(|error| (pattern.to_owned(), why(&error)))
        };
        let pattern = pattern.map(compile).transpose()?;
        Ok(Self { field, key, tests, pattern })
    }

    pub(crate) fn field(&self) -> ConditionField {
        self.field
    }

    pub(crate) fn key(&self) -> Option<&str> {
        self.key.as_deref()
    }

    /// Whether any of `values`, the request's for this condition's field and key, passes it.
    pub(crate) fn judge(&self, values: impl IntoIterator<Item = String>) -> Judged {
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

/// Why a pattern could not be read, in the compiler's last line, without the position it names: that counts the
/// anchoring the router adds, not the pattern as the deploy wrote it.
pub(crate) fn why(error: &fancy_regex::Error) -> String {
    let error = error.to_string();
    let last = error.lines().last().unwrap_or("not a pattern it reads").trim();
    last.split_once(": ")
        .filter(|(head, _)| head.starts_with("Parsing error at position"))
        .map_or(last, |(_, why)| why)
        .to_owned()
}

#[cfg(test)]
#[path = "condition_check_tests.rs"]
pub(crate) mod tests;
