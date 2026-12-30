//! The tests a Rust file holds, which of them a change itself adds or edits, and what `shake` says last of those it does
//! not run.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::{SCENARIOS, Test, began, by_a_macro, in_containers, in_packages, left_out, plural};
use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::scenarios::git;
use crate::{Result, containers};

/// A test in a file: its function's name, and its lines from its first attribute to its closing brace.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) name: String,
    lines: Vec<String>,
}

pub(super) fn code(text: &str) -> String {
    blank_literals(&strip_comments_preserving_newlines(text))
}

/// The functions under `#[test]`, `#[tokio::test]` and their like. One that a macro names is `$case`.
pub(super) fn tests_in(text: &str) -> Vec<Found> {
    // It has the lines of `text`, so what stands in the one is found in the other by its line.
    let code = code(text);
    let lines: Vec<&str> = text.lines().collect();
    let line = |at: usize| code.get(..at).unwrap_or_default().matches('\n').count();
    let is_word = |c: char| c == '$' || c == '_' || c.is_alphanumeric();
    let mut found = Vec::new();
    let mut marked = false;
    // Where the attributes read last begin, one right after the other, and where they end.
    let mut attributes: Option<(usize, usize)> = None;
    let mut at = 0;
    while let Some(next) = code.get(at..).and_then(|rest| rest.find(|c: char| c == '#' || is_word(c))) {
        at += next;
        let rest = code.get(at..).unwrap_or_default();
        if let Some(attribute) = rest.strip_prefix("#[") {
            let path = attribute.split(['(', ']', '=']).next().unwrap_or_default();
            marked |= path.rsplit("::").next().is_some_and(|last| last.trim() == "test");
            let follows = |end| code.get(end..at).is_some_and(|between| between.trim().is_empty());
            let first = attributes.filter(|(_, end)| follows(*end)).map_or(at, |(first, _)| first);
            at = end_of(&code, at, ']');
            attributes = Some((first, at));
            continue;
        }
        let word = rest.find(|c| !is_word(c)).unwrap_or(rest.len()).max(1);
        at += word;
        if marked && rest.get(..word) == Some("fn") {
            marked = false;
            let name = rest.get(word..).unwrap_or_default().trim_start();
            let name = name.split(['(', '<']).next().unwrap_or_default().trim().to_owned();
            let first = attributes.map_or(0, |(first, _)| line(first));
            let last = line(end_of(&code, at, '}').saturating_sub(1));
            let lines = lines.get(first..=last).unwrap_or_default();
            found.push(Found { name, lines: lines.iter().map(|line| (*line).to_owned()).collect() });
        }
    }
    found
}

/// Where the first `closing` bracket from `from` on that leaves none open ends, or what stands around it does.
fn end_of(code: &str, from: usize, closing: char) -> usize {
    let mut open = 0usize;
    for (at, c) in code.get(from..).unwrap_or_default().char_indices() {
        match c {
            '(' | '[' | '{' => open += 1,
            ')' | ']' | '}' if open == 0 => return from + at,
            ')' | ']' | '}' => {
                open -= 1;
                if open == 0 && c == closing {
                    return from + at + 1;
                }
            }
            _ => {}
        }
    }
    code.len()
}

/// The tests in `files` that the change since `base` adds, or of which it changed a line, committed or not. Those in the
/// file of a changed helper or constant are not among them, and all of a file that was not there are.
pub(super) fn edited(root: &Path, base: &str, files: &[String]) -> Result<BTreeSet<Test>> {
    let began = began(root, base)?;
    in_packages(root, files, |file, text| {
        let before = git(root, &["show", &format!("{began}:{file}")])?.unwrap_or_default();
        Ok(touched(&before, text))
    })
}

/// The tests of `after` that `before` does not have just so. By their text and not by the lines git names: for a test
/// put between two others, those often begin with the brace that closes the one before it.
fn touched(before: &str, after: &str) -> Vec<Found> {
    let mut before = tests_in(before);
    let mut after = tests_in(after);
    after.retain(|test| match before.iter().position(|was| was == test) {
        Some(same) => {
            before.swap_remove(same);
            false
        }
        None => true,
    });
    after
}

/// What is said of the tests `left` out: how many of each crate, why, those that the change itself adds or edits, and
/// how to run one. Without `edited`, those since the commit it names, they were asked for by name, and each is named.
pub(super) fn left(left: &[Test], edited: Option<(&str, &BTreeSet<Test>)>) -> String {
    let mut crates: BTreeMap<(&str, &str), Vec<&Test>> = BTreeMap::new();
    let mut said = Vec::new();
    for test in left {
        let (package, name) = test;
        let why = left_out(package, name).unwrap_or_default();
        if name == SCENARIOS {
            said.push(format!("left out: {package} {name}: {why}"));
        } else {
            crates.entry((package, why)).or_default().push(test);
        }
    }
    for ((package, why), tests) in crates {
        said.push(format!("left out: {} of {package}: {why}", plural(tests.len(), "test")));
        let is_named = |test: &&Test| edited.is_none_or(|(_, edited)| edited.contains(*test));
        let named: Vec<&Test> = tests.iter().copied().filter(is_named).collect();
        if edited.is_some() {
            let others = match tests.len() - named.len() {
                0 => String::new(),
                others => format!(", and {others} only stand in a file it changes"),
            };
            let these = if named.is_empty() { "none".to_owned() } else { named.len().to_string() };
            let colon = if named.is_empty() { "" } else { ":" };
            said.push(format!("the change itself adds or edits {these} of them{others}{colon}"));
        }
        said.extend(named.iter().map(|(package, name)| format!("  {package} {name}")));
        let base =
            edited.filter(|_| package == containers::CRATE && named.iter().any(|test| !by_a_macro(&test.1)));
        said.extend(base.map(|(base, _)| {
            format!("to run these, as root or with sudo: cargo xtask shake --containers --base {base}")
        }));
        said.push(if package == containers::CRATE {
            in_containers::RUN_ONE.to_owned()
        } else {
            format!("to run one: cargo nextest run -p {package} <name>")
        });
    }
    said.join("\n")
}

/// How it ended, and after that what is said of the tests `left` out: in the error of a red run, which is printed last.
pub(super) fn with_left(ended: Result, left: &str) -> Result<String> {
    match ended {
        ended if left.is_empty() => ended.map(|()| String::new()),
        Ok(()) => Ok(format!("\n{left}\n")),
        Err(why) => Err(format!("{why}\n\n{left}").into()),
    }
}

#[cfg(test)]
#[path = "shake_edited_tests.rs"]
mod tests;
