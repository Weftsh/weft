//! One route condition judged against the values a request holds for it (decisions 0150 and 0151), for a build
//! output's routes and vercel.json's alike: every test passed, and the pattern, if any, matched by the whole value. A
//! condition's pattern is compiled once. A value a pattern cannot judge in time (one a visitor chose to backtrack past
//! its limit) is neither a match nor a miss: the caller never lets it make a route apply, under `has` or `missing`.
//!
//! A condition that holds binds what its route may fill in (decision 0152): a key given no value, its value under its
//! name; a host matched by a pattern, the host as `host`; and the pattern's named groups, which win over either. A
//! query parameter's value is bound escaped as one, so what a visitor sends cannot end the part it is filled into.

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
    /// It holds, with what it binds, each name once.
    Holds(Vec<(String, String)>),
    Not,
    /// A pattern backtracked past its limit on a value of the request.
    Unsure,
}

/// The regular expression a condition's `pattern` is compiled as, to match a whole value.
pub(crate) fn expression(pattern: &str) -> String {
    format!("^(?:{pattern})$")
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
            crate::deploy_regex::compile(&expression(pattern))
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

    /// The names it binds when it holds, in the order it binds them.
    pub(crate) fn binds(&self) -> Vec<String> {
        let mut names: Vec<String> = match &self.pattern {
            None => self.bound_key("").into_iter().map(|(name, _)| name).collect(),
            Some(_) if self.field == ConditionField::Host => vec!["host".to_owned()],
            Some(_) => Vec::new(),
        };
        let groups = self.pattern.iter().flat_map(|pattern| pattern.capture_names().flatten());
        for group in groups {
            if !names.iter().any(|name| name == group) {
                names.push(group.to_owned());
            }
        }
        names
    }

    /// Whether any of `values`, the request's for this condition's field and key, passes it.
    pub(crate) fn judge(&self, values: impl IntoIterator<Item = String>) -> Judged {
        let any_case = self.field == ConditionField::Host;
        let mut unsure = false;
        for value in values {
            if !self.tests.iter().all(|test| test.passes(&value, any_case)) {
                continue;
            }
            let Some(pattern) = &self.pattern else { return Judged::Holds(self.bound_key(&value)) };
            match pattern.captures(&value) {
                Ok(Some(captures)) => {
                    let mut bound = Vec::new();
                    if self.field == ConditionField::Host {
                        bind(&mut bound, "host".to_owned(), value.clone());
                    }
                    for name in pattern.capture_names().flatten() {
                        if let Some(group) = captures.name(name) {
                            bind(&mut bound, name.to_owned(), self.escaped(group.as_str()));
                        }
                    }
                    return Judged::Holds(bound);
                }
                Ok(None) => {}
                Err(_) => unsure = true,
            }
        }
        if unsure { Judged::Unsure } else { Judged::Not }
    }

    /// What a key given no value binds: its value, under its name when a destination can say it.
    fn bound_key(&self, value: &str) -> Vec<(String, String)> {
        let speakable =
            |key: &&String| !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        match self.key.as_ref().filter(speakable) {
            Some(key) if self.tests.is_empty() => vec![(key.clone(), self.escaped(value))],
            _ => Vec::new(),
        }
    }

    /// `value` as it is bound: a query parameter's escaped as one, any other's as the request holds it.
    fn escaped(&self, value: &str) -> String {
        match self.field {
            ConditionField::Query => crate::transforms::encoded(value),
            _ => value.to_owned(),
        }
    }
}

/// `value` bound to `name` in `bound`, in place of what was bound to it before.
pub(crate) fn bind(bound: &mut Vec<(String, String)>, name: String, value: String) {
    match bound.iter_mut().find(|(known, _)| *known == name) {
        Some((_, old)) => *old = value,
        None => bound.push((name, value)),
    }
}

/// Why a pattern could not be read, in the compiler's last line, without the position it names: that counts the
/// anchoring the router adds, not the pattern as the deploy wrote it.
pub(crate) fn why(error: &crate::deploy_regex::Refused) -> String {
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
