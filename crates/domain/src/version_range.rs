//! Release versions and npm's version ranges, as `engines.node`, `.nvmrc` and `.node-version` write them
//! (decision 0090): `20`, `20.x`, `^20.11`, `~20.11.1`, `>=18 <23`, `18 || 20`, `18.0.0 - 20`. A version is three
//! numbers; pre-releases are not chosen, since Node's releases and the package managers' latest have none.

#![cfg_attr(not(test), deny(clippy::arithmetic_side_effects))]

use std::fmt;

use serde::{Deserialize, Serialize};

/// A release: `22.11.0`. Written without the `v` nodejs.org's index puts before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self { major, minor, patch }
    }

    /// `22.11.0` or `v22.11.0`, three numbers and nothing after them.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse::<u64>().ok()).flatten()
        });
        let version = Self::new(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.to_string()
    }
}

impl TryFrom<String> for Version {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text).ok_or_else(|| format!("`{text}` is not a version (three numbers, as 22.11.0)"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{text}` is not a version range npm reads: {why}")]
pub struct RangeError {
    pub text: String,
    pub why: String,
}

/// One bound a version is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    AtLeast(Version),
    Above(Version),
    Below(Version),
    AtMost(Version),
}

impl Bound {
    fn holds(self, version: &Version) -> bool {
        match self {
            Self::AtLeast(bound) => *version >= bound,
            Self::Above(bound) => *version > bound,
            Self::Below(bound) => *version < bound,
            Self::AtMost(bound) => *version <= bound,
        }
    }
}

/// An npm version range: any one of its sets (`||`), each a list of bounds a version meets all of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    text: String,
    sets: Vec<Vec<Bound>>,
}

impl Range {
    /// Exactly `version`.
    pub fn exactly(version: Version) -> Self {
        Self { text: version.to_string(), sets: vec![vec![Bound::AtLeast(version), Bound::AtMost(version)]] }
    }

    pub fn parse(text: &str) -> Result<Self, RangeError> {
        let refused = |why: &str| RangeError { text: text.to_owned(), why: why.to_owned() };
        let mut sets = Vec::new();
        for set in text.split("||") {
            sets.push(parse_set(set).map_err(|why| refused(&why))?);
        }
        Ok(Self { text: text.trim().to_owned(), sets })
    }

    /// The one version it allows, when it allows exactly one.
    pub fn only(&self) -> Option<Version> {
        match self.sets.as_slice() {
            [set] => match set.as_slice() {
                [Bound::AtLeast(low), Bound::AtMost(high)] if low == high => Some(*low),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn matches(&self, version: &Version) -> bool {
        self.sets.iter().any(|set| set.iter().all(|bound| bound.holds(version)))
    }

    /// Whether it allows any release of `major` (`>=1.2 <3` allows some 2.x.y), as npm's `intersects` with `major.x`
    /// answers. Within one major a set allows an unbroken run of releases, which starts at `major.0.0`, at one of its
    /// lower bounds, or just past one: trying those is enough.
    pub fn allows_major(&self, major: u64) -> bool {
        let mut tries = vec![Version::new(major, 0, 0)];
        for bound in self.sets.iter().flatten() {
            let (Bound::AtLeast(at) | Bound::Above(at) | Bound::Below(at) | Bound::AtMost(at)) = *bound;
            tries.extend([at, Version::new(at.major, at.minor, at.patch.saturating_add(1))]);
        }
        tries.iter().filter(|version| version.major == major).any(|version| self.matches(version))
    }

    /// As it was written.
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// One `||` alternative: comparators joined by spaces, or a hyphen range (`1.2 - 2`). Nothing at all is any version.
fn parse_set(set: &str) -> Result<Vec<Bound>, String> {
    let words = joined(set);
    if let [low, hyphen, high] = words.as_slice()
        && hyphen == "-"
    {
        let (low, high) = (Partial::parse(low)?, Partial::parse(high)?);
        let mut bounds: Vec<Bound> = low.floor().map(Bound::AtLeast).into_iter().collect();
        bounds.extend(high.ceiling_inclusive());
        return Ok(bounds);
    }
    let mut bounds = Vec::new();
    for word in &words {
        bounds.extend(comparator(word)?);
    }
    Ok(bounds)
}

/// The set's words, an operator joined to the version after it (`>= 18` is `>=18`).
fn joined(set: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in set.split_whitespace() {
        match words.last_mut() {
            Some(last) if matches!(last.as_str(), ">" | ">=" | "<" | "<=" | "=" | "^" | "~" | "~>") => {
                last.push_str(word);
            }
            _ => words.push(word.to_owned()),
        }
    }
    words
}

/// The bounds one comparator puts on a version, as npm's `semver` reads it.
fn comparator(word: &str) -> Result<Vec<Bound>, String> {
    let (op, rest) = ["~>", ">=", "<=", ">", "<", "=", "^", "~"]
        .iter()
        .find_map(|op| word.strip_prefix(op).map(|rest| (*op, rest)))
        .unwrap_or(("", word));
    let partial = Partial::parse(rest)?;
    Ok(match op {
        "" | "=" => partial.span(),
        ">=" => partial.floor().map(Bound::AtLeast).into_iter().collect(),
        ">" => partial.above().into_iter().collect(),
        "<" => match partial.floor() {
            Some(floor) => vec![Bound::Below(floor)],
            // `<*`: nothing is below every version.
            None => vec![Bound::Below(Version::new(0, 0, 0))],
        },
        "<=" => partial.ceiling_inclusive().into_iter().collect(),
        "^" => partial.caret(),
        _ => partial.tilde(),
    })
}

/// A version with parts left out or written as `x`: `20`, `20.x`, `20.11`, `*`.
#[derive(Debug, Clone, Copy)]
struct Partial {
    major: Option<u64>,
    minor: Option<u64>,
    patch: Option<u64>,
}

impl Partial {
    fn parse(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('v').unwrap_or(text);
        // A pre-release or build (`20.0.0-rc.1`, `+build`) is read as the release it leads to.
        let text = text.split(['-', '+']).next().unwrap_or_default();
        let mut parts = Vec::new();
        for part in text.split('.') {
            parts.push(match part {
                "" if text.is_empty() => None,
                "x" | "X" | "*" => None,
                digits if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) => {
                    Some(digits.parse::<u64>().map_err(|_| format!("{digits} is too large"))?)
                }
                other => return Err(format!("`{other}` is not a number")),
            });
        }
        if parts.len() > 3 {
            return Err("a version has at most three parts".to_owned());
        }
        let part = |n: usize| parts.get(n).copied().flatten();
        let (major, minor, patch) = (part(0), part(1), part(2));
        // A number after an `x` (`20.x.1`) means nothing more than the `x`.
        let minor = major.and(minor);
        let patch = minor.and(patch);
        Ok(Self { major, minor, patch })
    }

    /// The lowest version it names: its parts, the missing ones 0; none for `*`.
    fn floor(self) -> Option<Version> {
        self.major.map(|major| Version::new(major, self.minor.unwrap_or(0), self.patch.unwrap_or(0)))
    }

    /// The first version past every one it names: `20` → 21.0.0, `20.11` → 20.12.0; none for a whole version or `*`.
    fn next(self) -> Option<Version> {
        match (self.major, self.minor, self.patch) {
            (Some(major), None, _) => Some(Version::new(major.saturating_add(1), 0, 0)),
            (Some(major), Some(minor), None) => Some(Version::new(major, minor.saturating_add(1), 0)),
            _ => None,
        }
    }

    /// Every version it names: a whole version alone, a partial one all those it leaves open.
    fn span(self) -> Vec<Bound> {
        match (self.floor(), self.next()) {
            (None, _) => Vec::new(),
            (Some(floor), None) => vec![Bound::AtLeast(floor), Bound::AtMost(floor)],
            (Some(floor), Some(next)) => vec![Bound::AtLeast(floor), Bound::Below(next)],
        }
    }

    /// `>`: past a whole version, or past every version a partial one names.
    fn above(self) -> Option<Bound> {
        match (self.floor(), self.next()) {
            (None, _) => Some(Bound::Below(Version::new(0, 0, 0))),
            (Some(floor), None) => Some(Bound::Above(floor)),
            (Some(_), Some(next)) => Some(Bound::AtLeast(next)),
        }
    }

    /// `<=`: up to a whole version, or up to the last a partial one names.
    fn ceiling_inclusive(self) -> Option<Bound> {
        match (self.floor(), self.next()) {
            (None, _) => None,
            (Some(floor), None) => Some(Bound::AtMost(floor)),
            (Some(_), Some(next)) => Some(Bound::Below(next)),
        }
    }

    /// `^`: changes that leave its first part other than 0 as it is.
    fn caret(self) -> Vec<Bound> {
        let Some(floor) = self.floor() else { return Vec::new() };
        let next = match (self.major, self.minor, self.patch) {
            (Some(major), _, _) if major > 0 => Version::new(major.saturating_add(1), 0, 0),
            (Some(0), None, _) => Version::new(1, 0, 0),
            (Some(0), Some(minor), _) if minor > 0 || self.patch.is_none() => {
                Version::new(0, minor.saturating_add(1), 0)
            }
            _ => Version::new(0, 0, floor.patch.saturating_add(1)),
        };
        vec![Bound::AtLeast(floor), Bound::Below(next)]
    }

    /// `~`: patches when it names a minor version, minor versions when it names only a major one.
    fn tilde(self) -> Vec<Bound> {
        let Some(floor) = self.floor() else { return Vec::new() };
        let next = match self.minor {
            Some(minor) => Version::new(floor.major, minor.saturating_add(1), 0),
            None => Version::new(floor.major.saturating_add(1), 0, 0),
        };
        vec![Bound::AtLeast(floor), Bound::Below(next)]
    }
}

#[cfg(test)]
#[path = "version_range_tests.rs"]
mod tests;
