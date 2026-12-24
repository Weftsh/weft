//! Static gate: a check here that reads Rust is asked the hard cases, a quote, a comment and a string, by its own tests
//! (`crate::scan::at_the_edges`). Asked for in prose alone, they were forgotten: #91, #116 and #722 each brought a check
//! that a quote or a string misled.

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::security::without_tests;

const READERS: [&str; 3] = ["strip_comments_preserving_newlines", "blank_literals", "split_rust_statements"];
/// Where the readers are, which `scan_rust_tests.rs` asks more than this.
const THEIR_OWN: [&str; 2] = ["xtask/src/scan.rs", "xtask/src/scan_rust.rs"];
const HELPER: &str = "at_the_edges";

/// The checks that are not asked, each with why. It only gets shorter: an entry that is not needed is refused.
const NOT_ASKED: [(&str, &str); 1] =
    [("xtask/src/shake.rs", "#852 was changing its tests when this check came: ask it once that is merged")];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).ok();
    problems(files, &NOT_ASKED, read)
}

/// What is wrong with the checks among `files`, whose texts `read` gives, and with the list of those `not_asked`.
fn problems(
    files: &[String],
    not_asked: &[(&str, &str)],
    read: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut unasked = Vec::new();
    for file in files.iter().filter(|file| is_a_check(file)) {
        let Some(reader) = read(file).and_then(|text| unasked_reader(file, &text, &read)) else { continue };
        unasked.push(file.as_str());
        if !not_asked.iter().any(|(listed, _)| listed == file) {
            problems.push(format!(
                "{file}: reads Rust with `{reader}`, and its tests do not ask what a quote, a comment or a string does \
                 to it: call `crate::scan::at_the_edges` in its `#[cfg(test)]` module"
            ));
        }
    }
    for (listed, _) in not_asked.iter().filter(|(listed, _)| !unasked.contains(listed)) {
        problems.push(format!(
            "xtask/src/hard_cases.rs: `NOT_ASKED` has {listed}, which is gone, reads no Rust or is asked by now: take it \
             off the list"
        ));
    }
    problems
}

fn is_a_check(file: &str) -> bool {
    file.starts_with("xtask/src/")
        && file.ends_with(".rs")
        && !file.ends_with("_tests.rs")
        && !THEIR_OWN.contains(&file)
}

/// The reader `file` uses, when its tests do not ask the hard cases.
fn unasked_reader(file: &str, text: &str, read: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    // Most files name none, and reading comments out of every one is most of what this check would take.
    if !READERS.iter().any(|reader| text.contains(reader)) {
        return None;
    }
    let said = strip_comments_preserving_newlines(text);
    let code = blank_literals(&said);
    // Test items may stand above what ships: each is blanked where it is, and no line moves.
    let ships = without_tests(&code);
    let reader = READERS.into_iter().find(|reader| named(&ships, reader).next().is_some())?;
    let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
    let asked = asks(&code)
        || code
            .lines()
            .zip(said.lines())
            .zip(ships.lines())
            .filter(|((code, _), ships)| code.contains("#[path = ") && ships.is_empty())
            .filter_map(|((_, said), _)| {
                read(&format!("{dir}/{}", said.split_once("#[path = \"")?.1.split('"').next()?))
            })
            .any(|tests| asks(&blank_literals(&strip_comments_preserving_newlines(&tests))));
    (!asked).then_some(reader)
}

/// Whether `code` calls the helper. It is there for tests alone, so nothing that ships can.
fn asks(code: &str) -> bool {
    named(code, HELPER).any(|(before, after)| after.starts_with('(') && !before.trim_end().ends_with("fn"))
}

/// What stands before and after each place where `code` has `name` as a whole word.
fn named<'a>(code: &'a str, name: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let of_a_word = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(name)
        .filter_map(move |(at, _)| Some((code.get(..at)?, code.get(at + name.len()..)?)))
        .filter(move |(before, after)| !before.ends_with(of_a_word) && !after.starts_with(of_a_word))
}

#[cfg(test)]
#[path = "hard_cases_tests.rs"]
mod tests;
