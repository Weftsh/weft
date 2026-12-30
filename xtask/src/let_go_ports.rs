//! Static gate: a test never counts on a port it has let go of, which another test may take first ("Address already in
//! use", which failed CI on `main`). It listens on no port it picked with `weft_testkit::free_port` in the same call: its
//! own listener is `weft_testkit::listener`, bound from when its port is picked. And it reads no address off a listener
//! it drops in the same expression: one where nothing answers is `weft_testkit::closed_port`, held as long as it is kept.

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};
use crate::security::only_tests;

const PICKED: &str = "free_port()";
const BIND: &str = "bind(";
const READ: &str = "local_addr";

/// Finds each `bind` in test code whose address is written as a `free_port()`, or whose listener is gone once its own
/// address is read.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| file.ends_with(".rs")) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        // Reading comments and strings out of every file would take most of the check's time.
        if !text.contains(BIND) || !(text.contains(PICKED) || text.contains(READ)) {
            continue;
        }
        let code = test_code(file, &text);
        problems.extend(on_a_free_port(&code).into_iter().map(|line| {
            format!(
                "{file}:{line}: binds a `free_port()`, which another test may have taken since: listen on \
                 `weft_testkit::listener()`, or `listeners(..)` for one port at several addresses"
            )
        }));
        problems.extend(dropped(&code).into_iter().map(|line| {
            format!(
                "{file}:{line}: drops the listener whose address it reads, so another test may listen there: keep the \
                 listener, or take `weft_testkit::closed_port()` for an address where nothing answers"
            )
        }));
    }
    problems
}

/// `text` as code alone, without its comments and what its strings hold, and with nothing but the newlines of what
/// ships.
pub(crate) fn test_code(file: &str, text: &str) -> String {
    let code = blank_literals(&strip_comments_preserving_newlines(text));
    if a_tests_file(file) { code } else { only_tests(&code) }
}

/// The lines of `code` on which a `bind` starts that has a `free_port()` inside the call.
fn on_a_free_port(code: &str) -> Vec<usize> {
    binds(code).filter(|(_, rest)| arguments(rest).contains(PICKED)).map(|(line, _)| line).collect()
}

/// The lines of `code` on which a `bind` starts whose own result is asked for its address, which leaves nobody holding
/// the listener. Whatever the port: one the test named itself would not have to be read.
fn dropped(code: &str) -> Vec<usize> {
    binds(code).filter(|(_, rest)| asked_for_its_address(after_call(rest))).map(|(line, _)| line).collect()
}

/// Each call of a `bind` in `code`: its line, and what comes after its opening bracket.
fn binds(code: &str) -> impl Iterator<Item = (usize, &str)> {
    code.match_indices(BIND)
        .filter(|(at, _)| !code[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        .map(|(at, _)| (code[..at].matches('\n').count() + 1, &code[at + BIND.len()..]))
}

/// Whether what follows a call asks its result for its `local_addr()`, past any `?`, `.await` and other method called
/// on it first.
fn asked_for_its_address(mut rest: &str) -> bool {
    loop {
        rest = rest.trim_start_matches(|c: char| c == '?' || c.is_whitespace());
        let Some(called) = rest.strip_prefix('.') else { return false };
        let called = called.trim_start();
        let name = called.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(called.len());
        let (name, after) = called.split_at(name);
        if name == READ {
            return true;
        }
        rest = after.strip_prefix('(').map_or(after, |given| after_call(given));
    }
}

/// Whether all of `file` is test code: a test's own file, or one of the crates only tests use.
fn a_tests_file(file: &str) -> bool {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.ends_with("_tests.rs")
        || name.starts_with("tests_")
        || file.ends_with("/tests.rs")
        || file.contains("/tests/")
        || file.starts_with("crates/testkit/src/")
        || file.starts_with("crates/features/src/")
        || crate::test_programs::FOR_TESTS.contains(&file)
}

/// What follows a call, of whose `rest` after its opening bracket this is given.
fn after_call(rest: &str) -> &str {
    let closed = &rest[arguments(rest).len()..];
    closed.strip_prefix(')').unwrap_or(closed)
}

/// What a call is given: `rest`, which starts after its opening bracket, up to the one that closes it.
fn arguments(rest: &str) -> &str {
    let mut open = 1usize;
    for (at, c) in rest.char_indices() {
        match c {
            '(' => open += 1,
            ')' => open -= 1,
            _ => {}
        }
        if open == 0 {
            return &rest[..at];
        }
    }
    rest
}

#[cfg(test)]
#[path = "let_go_ports_tests.rs"]
mod tests;
