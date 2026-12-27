//! Static gate: a test of xtask starts `bash`, `sh` and `node` in a language that is there (#861). Bash warns of one that
//! is not before it runs anything, `node --test` hands the caller's on, and a test that compares what they print fails.
//! The tests of the crates and the programs start only `bash` so, and say the language themselves (#868).

use std::path::Path;

use crate::scan::{blank_literals, strip_comments_preserving_newlines};

const PROGRAMS: [&str; 3] = ["bash", "sh", "node"];
/// What only tests use, and has no `_tests` in its name.
pub(crate) const FOR_TESTS: [&str; 2] =
    ["xtask/src/deploy_scripts_sandbox.rs", "xtask/src/changelog_repo.rs"];

/// `program` for a test to start, which says the same whatever language its caller has.
#[cfg(test)]
pub(crate) fn program(name: &str) -> std::process::Command {
    let mut command = std::process::Command::new(name);
    command.env("LC_ALL", "C");
    command
}

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        let (of_xtask, of_a_crate) = (is_for_tests(file), is_a_crates_test(file));
        if !of_xtask && !of_a_crate {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        if of_a_crate {
            problems.extend(bash_in_the_callers_language(&text).into_iter().map(|line| {
                format!(
                    "{file}:{line}: starts `bash` with its caller's language, and one that is not installed adds a \
                     warning to what it prints: give it `.env(\"LC_ALL\", \"C\")` before anything else"
                )
            }));
            continue;
        }
        problems.extend(in_the_callers_language(&text).into_iter().map(|(line, name)| {
            format!(
                "{file}:{line}: starts `{name}` with its caller's language, and one that is not installed adds a \
                 warning to what it prints: start it with `crate::test_programs::program(\"{name}\")`"
            )
        }));
    }
    problems
}

fn is_for_tests(file: &str) -> bool {
    (file.starts_with("xtask/src/") && file.ends_with("_tests.rs")) || FOR_TESTS.contains(&file)
}

fn is_a_crates_test(file: &str) -> bool {
    (file.starts_with("crates/") || file.starts_with("bins/"))
        && (file.ends_with("_tests.rs")
            || file.ends_with("/tests.rs")
            || (file.contains("/tests/") && file.ends_with(".rs")))
}

/// The lines of `text` that start `bash` by name and do not give it a language first: in the same chain, or as the next
/// thing done with the variable that holds it.
fn bash_in_the_callers_language(text: &str) -> Vec<usize> {
    const CALL: &str = "Command::new(\"bash\")";
    const BARE: &str = "Command::new(bash)";
    const GIVEN: &str = ".env(LC_ALL, C)";
    if !text.contains(CALL) {
        return Vec::new();
    }
    let unquoted = strip_comments_preserving_newlines(text)
        .replace(CALL, BARE)
        .replace(".env(\"LC_ALL\", \"C\")", GIVEN);
    let code = blank_literals(&unquoted);
    let mut found = Vec::new();
    for (at, call) in code.match_indices(BARE) {
        let (before, after) = code.split_at(at + call.len());
        let next = after.trim_start();
        let next = next.strip_prefix(';').map_or(next, |statement| {
            statement.trim_start().trim_start_matches(|c: char| c.is_alphanumeric() || c == '_').trim_start()
        });
        if !next.starts_with(GIVEN) {
            found.push(before.matches('\n').count() + 1);
        }
    }
    found
}

/// The lines of `text` that start one of the programs by name, and which.
fn in_the_callers_language(text: &str) -> Vec<(usize, &'static str)> {
    let by_name =
        PROGRAMS.map(|name| (name, format!("Command::new(\"{name}\")"), format!("Command::new({name})")));
    // Most files start none, and reading comments out of every one is most of what this check would take.
    if !by_name.iter().any(|(_, call, _)| text.contains(call.as_str())) {
        return Vec::new();
    }
    // Without its quotes the name outlives the blanking of strings, unless the whole call is in one.
    let unquoted = by_name
        .iter()
        .fold(strip_comments_preserving_newlines(text), |text, (_, call, bare)| text.replace(call, bare));
    let mut found = Vec::new();
    for (line, code) in blank_literals(&unquoted).lines().enumerate() {
        for (name, _, bare) in &by_name {
            found.extend(code.matches(bare.as_str()).map(|_| (line + 1, *name)));
        }
    }
    found
}

#[cfg(test)]
#[path = "test_programs_tests.rs"]
mod tests;
