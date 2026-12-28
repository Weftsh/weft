//! Static gate: a check here that reads Rust is asked the hard cases, a quote, a comment and a string, by its own tests
//! (`crate::scan::at_the_edges`). Asked for in prose alone, they were forgotten: #91, #116 and #722 each brought a check
//! that a quote or a string misled. One that reads a call or an object of a script is asked its layouts (`scripts`).

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::security::without_tests;

#[path = "hard_cases_scripts.rs"]
mod scripts;

const READERS: [&str; 4] =
    ["strip_comments_preserving_newlines", "blank_literals", "split_rust_statements", "literals_of"];
/// Where the readers are, which `scan_rust_tests.rs` asks more than this.
const THEIR_OWN: [&str; 2] = ["xtask/src/scan.rs", "xtask/src/scan_rust.rs"];
const HELPER: &str = "at_the_edges";

/// The checks that are not asked, each with why. It only gets shorter: an entry that is not needed is refused.
const NOT_ASKED: [(&str, &str); 1] =
    [("xtask/src/shake.rs", "#852 was changing its tests when this check came: ask it once that is merged")];

/// The same for the checks that read scripts, and the layouts.
const NOT_ASKED_OF_SCRIPTS: [(&str, &str); 8] = [
    ("xtask/src/security/asks_first.rs", "#1868 mends it"),
    ("xtask/src/security/host_scripts.rs", "#1868 mends it"),
    ("xtask/src/web_graph.rs", "#1868 mends it"),
    ("xtask/src/started_by_path.rs", "#1869 asks it"),
    ("xtask/src/security/browser_tells.rs", "#1869 asks it"),
    ("xtask/src/walk_areas.rs", "#1869 asks it"),
    (
        "xtask/src/web_rules.rs",
        "it says so when it cannot read a `preload(…)`, and was seen to in every layout; it is at its 400 lines, so its \
         tests go to a file of their own first",
    ),
    (
        "xtask/src/site_copy_paint.rs",
        "it reads stylesheets; a `face(…)` it does not see is a weight no sheet may use, so it refuses more, not less",
    ),
];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let read = |file: &str| std::fs::read_to_string(root.join(file)).ok();
    let mut found = problems(files, &NOT_ASKED, read);
    found.extend(scripts::problems(files, &NOT_ASKED_OF_SCRIPTS, read));
    found
}

/// What is wrong with the checks among `files` that read Rust, whose texts `read` gives, and with the list of those
/// `not_asked`.
fn problems(
    files: &[String],
    not_asked: &[(&str, &str)],
    read: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    let checks = files.iter().filter(|file| is_a_check(file) && !THEIR_OWN.contains(&file.as_str()));
    refused(checks, ("NOT_ASKED", not_asked), "Rust", |file| {
        let reader = unasked_reader(file, &read(file)?, &read)?;
        Some(format!(
            "reads Rust with `{reader}`, and its tests do not ask what a quote, a comment or a string does to it: call \
             `crate::scan::at_the_edges` in its `#[cfg(test)]` module"
        ))
    })
}

/// What `unasked` says of each of `checks`, but for those on the `list`, and each entry there that is not needed.
fn refused<'a>(
    checks: impl Iterator<Item = &'a String>,
    (list, not_asked): (&str, &[(&str, &str)]),
    language: &str,
    unasked: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    let found: Vec<_> = checks.filter_map(|file| Some((file.as_str(), unasked(file)?))).collect();
    let listed = |file: &str| not_asked.iter().any(|(listed, _)| *listed == file);
    let mut problems: Vec<_> =
        found.iter().filter(|(file, _)| !listed(file)).map(|(file, why)| format!("{file}: {why}")).collect();
    for (listed, _) in not_asked.iter().filter(|(listed, _)| !found.iter().any(|(file, _)| file == listed)) {
        problems.push(format!(
            "xtask/src/hard_cases.rs: `{list}` has {listed}, which is gone, reads no {language} or is asked by now: take \
             it off the list"
        ));
    }
    problems
}

fn is_a_check(file: &str) -> bool {
    file.starts_with("xtask/src/") && file.ends_with(".rs") && !file.ends_with("_tests.rs")
}

/// The reader `file` uses, when its tests do not ask the hard cases.
fn unasked_reader(file: &str, text: &str, read: impl Fn(&str) -> Option<String>) -> Option<&'static str> {
    // Most files name none, and reading comments out of every one is most of what this check would take.
    if !READERS.iter().any(|reader| text.contains(reader)) {
        return None;
    }
    let said = strip_comments_preserving_newlines(text);
    // Test items may stand above what ships: each is blanked where it is, and no line moves.
    let ships = without_tests(&blank_literals(&said));
    let reader = READERS.into_iter().find(|reader| named(&ships, reader).next().is_some())?;
    (!asked(file, &said, HELPER, read)).then_some(reader)
}

/// Whether the tests of `file` call `helper`, in its own test module or in the one its `#[path]` names. `said` is its
/// text without comments.
fn asked(file: &str, said: &str, helper: &str, read: impl Fn(&str) -> Option<String>) -> bool {
    let code = blank_literals(said);
    let ships = without_tests(&code);
    let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir);
    asks(&code, helper)
        || code
            .lines()
            .zip(said.lines())
            .zip(ships.lines())
            .filter(|((code, _), ships)| code.contains("#[path = ") && ships.is_empty())
            .filter_map(|((_, said), _)| {
                read(&format!("{dir}/{}", said.split_once("#[path = \"")?.1.split('"').next()?))
            })
            .any(|tests| asks(&blank_literals(&strip_comments_preserving_newlines(&tests)), helper))
}

/// Whether `code` calls `helper`. It is there for tests alone, so nothing that ships can.
fn asks(code: &str, helper: &str) -> bool {
    named(code, helper).any(|(before, after)| after.starts_with('(') && !before.trim_end().ends_with("fn"))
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
