//! Static gate: a test of xtask's gets at this repository through `own_tree.rs` alone, which refuses a file whose change
//! does not start the test. A path that `include_str!` and its like name is asked the same here, where it is written.
//!
//! Not seen: a relative path that a test reads, such as `read_to_string("../crates/domain/src/lib.rs")`. Cargo runs the
//! tests in `xtask/`, so it finds the file, and a change to that may start no test.

use std::path::Path;

use crate::affected::plan_for;
use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::security::{included, line_of};

/// The files that may name their own folder.
const LEFT_OUT: [(&str, &str); 5] = [
    ("xtask/src/own_tree.rs", "the one way there is"),
    ("xtask/src/main.rs", "the program's own root, which every gate is given"),
    (
        "xtask/src/other_tree.rs",
        "it asks cargo which tree this runs in, to compare that with the one it was built in",
    ),
    ("xtask/build.rs", "it runs before there is an `own_tree.rs` to ask, and is no test"),
    ("xtask/tests/started_by_path.rs", "another crate, which cannot use `own_tree.rs`, and it reads nothing"),
];

/// How many places are not moved to `own_tree.rs` yet (#1189, #1190), by how the file's name starts: the first that
/// fits counts it, and the last fits any. It only gets shorter.
const NOT_MOVED: [(&str, usize); 5] =
    [("workflows", 15), ("deploy_scripts", 1), ("changelog", 4), ("factory", 6), ("", 56)];

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let sources: Vec<(&str, String)> = files
        .iter()
        .filter(|file| file.starts_with("xtask/") && file.ends_with(".rs"))
        .filter_map(|file| Some((file.as_str(), std::fs::read_to_string(root.join(file)).ok()?)))
        .collect();
    problems(&sources, &NOT_MOVED, starts_the_tests)
}

/// Whether a change to `path` alone runs xtask's tests: a file, or a folder with the `/` it ends in. xtask depends on no
/// crate of the workspace, so nothing has to be known of those.
pub(crate) fn starts_the_tests(path: &str) -> bool {
    path.starts_with("xtask/") || plan_for(&[path.to_owned()], &[]).rust.has("xtask")
}

pub(crate) fn line_to_add(path: &str) -> String {
    format!("add `(\"{path}\", \"xtask\"),` to `READ_BY_TESTS` in xtask/src/affected.rs")
}

/// What is wrong with `sources`, each a file and its text, when `starts` says whether a change to a path runs the tests.
fn problems(
    sources: &[(&str, String)],
    not_moved: &[(&str, usize)],
    starts: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut places = vec![Vec::new(); not_moved.len()];
    for (file, text) in sources {
        // Reading comments out of every file is most of what this check would take, and most files have none of these.
        if !["env!", "include", "workspace_root", OWN_NAME].iter().any(|word| text.contains(word)) {
            continue;
        }
        let said = strip_comments_preserving_newlines(text);
        for (at, path) in included(file, &said) {
            if is_code(&said, at) && !starts(&path) {
                problems.push(format!(
                    "{file}:{}: compiles in {path}, and a change to that alone does not run xtask's tests: {}",
                    line_of(&said, at),
                    line_to_add(&path)
                ));
            }
        }
        if LEFT_OUT.iter().any(|(left_out, _)| left_out == file) {
            continue;
        }
        let name = file.rsplit('/').next().unwrap_or_default();
        let listed = not_moved.iter().position(|(start, _)| name.starts_with(start));
        for (at, way) in ways_around(&said) {
            let place = format!("{file}:{}", line_of(&said, at));
            match listed.and_then(|listed| places.get_mut(listed)) {
                Some(places) if way == OWN_FOLDER => places.push(place),
                _ => problems.push(format!("{place}: `{way}` {INSTEAD}")),
            }
        }
    }
    problems.extend(not_moved.iter().zip(&places).filter_map(|(listed, places)| miscounted(*listed, places)));
    problems
}

const OWN_NAME: &str = "\"CARGO_MANIFEST_DIR\"";
const OWN_FOLDER: &str = "env!(\"CARGO_MANIFEST_DIR\")";
const INSTEAD: &str = "gets a test at a file whose change may not start it: ask `crate::own_tree::file(\"<path from the \
                       root>\")` for it, or `crate::own_tree::whole()`, whose comment says who may. Code \
                       that is not a test joins the root it is given";
/// What asks for the same folder when the program runs, and how it is said.
const RUNNING: [(&str, &str); 2] =
    [("var", "var(\"CARGO_MANIFEST_DIR\")"), ("var_os", "var_os(\"CARGO_MANIFEST_DIR\")")];

/// Each place in `said`, a text without its comments, that gets at the repository in a way of its own, and which way.
fn ways_around(said: &str) -> Vec<(usize, &'static str)> {
    let after = |at: usize, word: &str| said.get(at + word.len()..).unwrap_or_default();
    let own_folder = said.match_indices("env!").filter(|(at, word)| {
        let asked = after(*at, word).trim_start().trim_start_matches(['(', '[', '{']).trim_start();
        asked.starts_with(OWN_NAME)
    });
    let running = said.match_indices(OWN_NAME).filter_map(|(at, _)| {
        let called = said.get(..at)?.trim_end().strip_suffix('(')?.trim_end();
        let start = called.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_').len();
        let (_, way) = RUNNING.iter().find(|(name, _)| called.get(start..) == Some(*name))?;
        Some((start, *way))
    });
    // A variable of that name is none: the program's own is called, or named by its path.
    let programs = said.match_indices("workspace_root").filter(|(at, word)| {
        let before = said.get(..*at).unwrap_or_default();
        let whole_word = !before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
        let called = after(*at, word).starts_with('(');
        whole_word && (called || (before.ends_with("::") && !after(*at, word).starts_with('_')))
    });
    let found = own_folder
        .map(|(at, _)| (at, OWN_FOLDER))
        .chain(programs.map(|(at, _)| (at, "workspace_root")))
        .chain(running);
    found.filter(|(at, _)| is_code(said, *at)).collect()
}

/// Whether what stands at `at` is code, and not inside a string: a sign put there is still there with the strings blank.
fn is_code(said: &str, at: usize) -> bool {
    blank_literals(&format!("{}\0", said.get(..at).unwrap_or_default())).ends_with('\0')
}

fn miscounted((start, allowed): (&str, usize), places: &[String]) -> Option<String> {
    let there = places.len();
    let whose = if start.is_empty() { "all other files".to_owned() } else { format!("`{start}`") };
    let list = "`NOT_MOVED` in xtask/src/own_tree_ways.rs";
    match there.cmp(&allowed) {
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(format!(
            "`{OWN_FOLDER}` {INSTEAD}. {list} has {allowed} for {whose}, and never more, but there are {there}: {}",
            places.join(", ")
        )),
        std::cmp::Ordering::Less if there == 0 => {
            Some(format!("{list} has {allowed} for {whose}, and there are none left: take the line out"))
        }
        std::cmp::Ordering::Less => {
            Some(format!("{list} has {allowed} for {whose}, and there are fewer: write {there}"))
        }
    }
}

#[cfg(test)]
#[path = "own_tree_ways_tests.rs"]
mod tests;
