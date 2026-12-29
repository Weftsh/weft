//! The changelog (decision 0110): its shape, held by the static checks, and the gate that a change to what users
//! are promised (a scenario, or an operation) says what it gives them there.

use std::path::Path;

#[path = "changelog_gate.rs"]
mod gate;
#[path = "changelog_merges.rs"]
mod merges;
#[path = "changelog_new.rs"]
mod new;
#[cfg(test)]
#[path = "changelog_notes_tests.rs"]
mod notes_tests;
#[path = "changelog_push.rs"]
mod push;
#[cfg(test)]
#[path = "changelog_repo.rs"]
pub(crate) mod repo;
#[path = "changelog_walk.rs"]
mod walk;

pub(crate) use gate::{Change, hold};
pub(crate) use new::list;
pub(crate) use push::{REFUSED, Refused, ask, here};

/// Where the changelog is.
pub(crate) const FILE: &str = "CHANGELOG.md";

/// What is wrong with the changelog's shape: an `## Unreleased` section first, then each release as
/// `## <version> (<YYYY-MM-DD>)`, and nothing a merge left behind (`changelog_merges.rs`).
pub(crate) fn shape(root: &Path) -> Vec<String> {
    match std::fs::read_to_string(root.join(FILE)) {
        Ok(text) => problems(&text),
        Err(error) => vec![format!("{FILE} cannot be read: {error}")],
    }
}

fn problems(text: &str) -> Vec<String> {
    let headings: Vec<&str> = text.lines().filter(|line| line.starts_with("## ")).collect();
    let mut problems = Vec::new();
    if headings.first() != Some(&"## Unreleased") {
        problems.push(format!(
            "{FILE}'s first section is `## Unreleased`, for what has landed since the last release"
        ));
    }
    for heading in headings.iter().skip(1) {
        if !is_release(heading) {
            problems.push(format!(
                "{FILE}: `{heading}` is not a release's heading, `## <version> (<YYYY-MM-DD>)`, and only the first \
                 section is `## Unreleased`"
            ));
        }
    }
    problems.extend(merges::problems(text));
    problems
}

/// The version of each release that has a section of its own in the changelog `text`.
pub(crate) fn releases(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter(|line| is_release(line))
        .filter_map(|heading| heading.strip_prefix("## ")?.split_once(" (").map(|(version, _)| version))
}

/// `## 0.1.0 (2026-12-20)`, or a pre-release such as `## 0.2.0-rc.1 (2027-01-04)`.
fn is_release(heading: &str) -> bool {
    let Some((version, date)) = heading.strip_prefix("## ").and_then(|rest| rest.split_once(" (")) else {
        return false;
    };
    let Some(date) = date.strip_suffix(')') else { return false };
    let (core, pre) = version.split_once('-').unwrap_or((version, ""));
    let numbers: Vec<&str> = core.split('.').collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let pre_ok = pre.is_empty() || pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
    let date_parts: Vec<&str> = date.split('-').collect();
    numbers.len() == 3
        && numbers.iter().all(|n| digits(n))
        && pre_ok
        && date_parts.len() == 3
        && date_parts.iter().zip([4, 2, 2]).all(|(part, len)| part.len() == len && digits(part))
}

/// Whether `path` is where a user is promised something: a scenario, or an operation of the contract.
fn promises(path: &str) -> bool {
    let scenario = path.starts_with("specs/features/") && path.ends_with(".feature");
    let operation = path.starts_with("crates/contracts/src/catalog")
        && path.ends_with(".rs")
        && !path.ends_with("_tests.rs");
    scenario || operation
}

/// What the changes in `changed` do to what users are promised, which they have to say, or `None`.
fn promised(changed: &[String]) -> Option<String> {
    let paths: Vec<&str> = changed.iter().map(String::as_str).filter(|path| promises(path)).collect();
    let first = paths.first()?;
    let more = match paths.len() {
        1 => String::new(),
        n => format!(" and {} more", n - 1),
    };
    Some(format!("{first}{more} changed what users are promised"))
}

#[cfg(test)]
#[path = "changelog_tests.rs"]
mod tests;
