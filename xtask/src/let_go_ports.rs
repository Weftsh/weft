//! Static gate: a test never listens on a port it picked with `weft_testkit::free_port` in the same call. That port was
//! let go of, so another test may take it first ("Address already in use", which failed CI on `main`): a test's own
//! listener is `weft_testkit::listener`, bound from when its port is picked.

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};

const PICKED: &str = "free_port()";
const BIND: &str = "bind(";

/// Finds each `bind` in test code whose address is written as a `free_port()`.
pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files.iter().filter(|file| file.ends_with(".rs")) {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        // Few files name it, and reading comments and strings out of every one would take most of the check's time.
        if !text.contains(PICKED) {
            continue;
        }
        problems.extend(bound_in(file, &text).into_iter().map(|line| {
            format!(
                "{file}:{line}: binds a `free_port()`, which another test may have taken since: listen on \
                 `weft_testkit::listener()`, or `listeners(..)` for one port at several addresses"
            )
        }));
    }
    problems
}

/// The lines of `text`'s test code on which a `bind` starts that has a `free_port()` inside the call.
fn bound_in(file: &str, text: &str) -> Vec<usize> {
    let code = blank_literals(&strip_comments_preserving_newlines(text));
    let from = if only_tests(file) { Some(0) } else { code.find("#[cfg(test)]") };
    let Some(from) = from else { return Vec::new() };
    code.match_indices(BIND)
        .filter(|(at, _)| *at >= from)
        .filter(|(at, _)| !code[..*at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        .filter(|(at, _)| arguments(&code[at + BIND.len()..]).contains(PICKED))
        .map(|(at, _)| code[..at].matches('\n').count() + 1)
        .collect()
}

/// Whether all of `file` is test code: a test's own file, or one of the crates only tests use.
fn only_tests(file: &str) -> bool {
    file.ends_with("_tests.rs")
        || file.ends_with("/tests.rs")
        || file.contains("/tests/")
        || file.starts_with("crates/testkit/src/")
        || file.starts_with("crates/features/src/")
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
