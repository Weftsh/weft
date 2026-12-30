//! Names people choose, and the DNS-safe labels made from them.

use std::fmt;

use crate::ids::{ProjectId, ServiceId};

/// Longest project slug. Leaves room for a branch label and a scope inside one 63-character DNS label.
pub const MAX_PROJECT_LEN: usize = 30;
/// Longest branch label: 63 (DNS label limit) - 30 (project) - 1 (`-`) - 8 (scope) - 2 (`--` separator).
pub const MAX_BRANCH_LEN: usize = 22;
/// Characters of a project's scope in its free host (decision 0195).
pub const SCOPE_LEN: usize = 8;
/// The separator between branch and project in a preview label. Neither part may contain it.
pub const SEPARATOR: &str = "--";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("a project name cannot be empty")]
    Empty,
    #[error("a project name is at most {MAX_PROJECT_LEN} characters")]
    TooLong,
    #[error("a project name uses lowercase letters, digits and single hyphens only")]
    InvalidCharacter,
    #[error("a project name starts with a letter")]
    MustStartWithLetter,
    #[error("a project name cannot end with a hyphen")]
    TrailingHyphen,
    #[error("a project name cannot contain `--`: it separates branch from project in preview URLs")]
    DoubleHyphen,
}

/// A project's name as it appears in URLs, such as `my-app`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectSlug(String);

impl ProjectSlug {
    pub fn parse(name: &str) -> Result<Self, NameError> {
        let first = name.chars().next().ok_or(NameError::Empty)?;
        if name.len() > MAX_PROJECT_LEN {
            return Err(NameError::TooLong);
        }
        if !name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(NameError::InvalidCharacter);
        }
        if !first.is_ascii_lowercase() {
            return Err(NameError::MustStartWithLetter);
        }
        if name.ends_with('-') {
            return Err(NameError::TrailingHyphen);
        }
        if name.contains(SEPARATOR) {
            return Err(NameError::DoubleHyphen);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A git branch reduced to a DNS-safe label: `feature/Login_v2` becomes `feature-login-v2`.
///
/// Long names are cut and given a short hash of the full branch name, so two long branches that share a
/// prefix still get different preview URLs. A name of two characters gets the hash too: before the `--` that ends it
/// in a preview's host, `qa` would put hyphens third and fourth, where they mark a label as reserved (`xn--`), and
/// public authorities refuse to certify those.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BranchLabel(String);

impl BranchLabel {
    pub fn from_branch(branch: &str) -> Self {
        let mut label = String::with_capacity(branch.len());
        for c in branch.chars() {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                label.push(c);
            } else if !label.is_empty() && !label.ends_with('-') {
                label.push('-');
            }
        }
        let label = label.trim_end_matches('-');
        if label.is_empty() {
            return Self(format!("b-{}", short_hash(branch)));
        }
        let hash = short_hash(branch);
        if label.len() == 2 {
            return Self(format!("{label}-{hash}"));
        }
        if label.len() <= MAX_BRANCH_LEN {
            return Self(label.to_owned());
        }
        let keep = MAX_BRANCH_LEN - hash.len() - 1;
        let prefix = label.get(..keep).unwrap_or(label).trim_end_matches('-');
        Self(format!("{prefix}-{hash}"))
    }

    /// The label a branch of two characters had before it got its hash (`qa`): its preview answers there too, so an
    /// address given out before still leads to it. `None` for every other branch.
    pub fn given_before(branch: &str) -> Option<Self> {
        let label = Self::from_branch(branch);
        let short = label.0.strip_suffix(&short_hash(branch))?.strip_suffix('-')?;
        (short.len() == 2).then(|| Self(short.to_owned()))
    }

    /// Accepts a label as `from_branch` or `given_before` produces it; used when parsing a hostname back.
    pub fn parse_label(label: &str) -> Option<Self> {
        let valid = !label.is_empty()
            && label.len() <= MAX_BRANCH_LEN
            && label.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
            && !label.contains(SEPARATOR);
        valid.then(|| Self(label.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for BranchLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Eight DNS-safe characters derived from a project id, so two teams' projects of the same name get
/// different free hosts (decision 0195). Taken from the id's suffix when it is long enough; otherwise a
/// short hash of the whole id, padded, so test ids such as `prj_1` stay stable and distinct.
pub fn project_scope(id: &ProjectId) -> String {
    scope(id.as_str(), "prj_")
}

/// The same of a marketplace service's id, so two teams' services of the same name get different hosts too.
pub(crate) fn service_scope(id: &ServiceId) -> String {
    scope(id.as_str(), "svc_")
}

fn scope(id: &str, prefix: &str) -> String {
    let raw = id.strip_prefix(prefix).unwrap_or(id);
    let cleaned: String =
        raw.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect();
    if cleaned.len() >= SCOPE_LEN {
        return cleaned.chars().take(SCOPE_LEN).collect();
    }
    let mut out = cleaned;
    out.push_str(&short_hash(id));
    out.push_str("00000000");
    out.chars().take(SCOPE_LEN).collect()
}

/// Whether `scope` is exactly what [`project_scope`] produces: eight lowercase letters or digits.
pub fn is_project_scope(scope: &str) -> bool {
    scope.len() == SCOPE_LEN && scope.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Six base-36 characters of FNV-1a over the input: stable across builds and platforms.
fn short_hash(input: &str) -> String {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in input.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    let alphabet = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = String::with_capacity(6);
    for _ in 0..6 {
        let digit = usize::try_from(hash % 36).unwrap_or(0);
        out.push(alphabet.get(digit).map_or('0', |b| char::from(*b)));
        hash /= 36;
    }
    out
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
