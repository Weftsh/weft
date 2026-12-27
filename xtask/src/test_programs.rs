//! Static gate: a test of xtask starts `bash`, `sh` and `node` in a language that is there (#861). Bash warns of one that
//! is not before it runs anything, `node --test` hands the caller's on, and a test that compares what they print fails.
//! The tests of the crates and the programs start only `bash` so, and say the language themselves (#868). And no test
//! starts `git` by name: with `GIT_DIR` set by its caller, what it commits lands on the caller's branch (#1533). Nor does
//! what ships, but in the two places that take such variables away (#1548). xtask's gates heed them: a hook runs them.

use std::path::Path;

use crate::let_go_ports::test_code;
use crate::scan::{blank_literals, strip_comments_preserving_newlines};

const PROGRAMS: [&str; 4] = ["bash", "sh", "node", "git"];
/// What only tests use, and has no `_tests` in its name.
pub(crate) const FOR_TESTS: [&str; 2] =
    ["xtask/src/deploy_scripts_sandbox.rs", "xtask/src/changelog_repo.rs"];
/// Where `weft_testkit::git` is, the one place of the crates' test code that starts git by name.
const GIT_HELPER: &str = "crates/testkit/src/git.rs";

/// Where what ships starts git by name, without its caller's variables that name a repository.
const SHIPS_GIT: [&str; 2] = ["bins/cli/src/git.rs", "crates/adapters/git/src/lib.rs"];

/// `program` for a test to start, which says the same whatever language its caller has, reaches no repository the
/// caller's variables name, and has none of the caller's settings for git: with `commit.gpgsign` a script that commits
/// asks for their signature, and fails when that cannot be had.
#[cfg(test)]
pub(crate) fn program(name: &str) -> std::process::Command {
    let mut command = crate::gates::command(Path::new("."), name, &[], &[]).unwrap();
    command.env("LC_ALL", "C").env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null");
    command
}

pub(crate) fn shape(root: &Path, files: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    for file in files {
        let (for_xtasks_tests, of_a_crate) = (is_for_tests(file), is_of_a_crate(file));
        let of_xtask = file.starts_with("xtask/src/") && file.ends_with(".rs");
        if !of_xtask && !of_a_crate {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(file)) else { continue };
        // All of a file for xtask's tests is read below, for `git` among the others.
        if !for_xtasks_tests {
            problems.extend(git_in_the_callers_repository(file, &text).into_iter().map(|(line, instead)| {
                format!(
                    "{file}:{line}: starts `git` with its caller's variables, and one that names a repository has it \
                     work there, whatever folder it is told of: {instead}"
                )
            }));
        }
        if is_a_crates_test(file) {
            problems.extend(bash_in_the_callers_language(&text).into_iter().map(|line| {
                format!(
                    "{file}:{line}: starts `bash` with its caller's language, and one that is not installed adds a \
                     warning to what it prints: give it `.env(\"LC_ALL\", \"C\")` before anything else"
                )
            }));
        }
        if !for_xtasks_tests {
            continue;
        }
        problems.extend(in_the_callers_language(&text).into_iter().map(|(line, name)| {
            format!(
                "{file}:{line}: starts `{name}` with its caller's language and git's variables: a language that is not \
                 installed adds a warning to what it prints, and git writes to the repository they name: start it with `crate::test_programs::program(\"{name}\")`"
            )
        }));
    }
    problems
}

fn is_for_tests(file: &str) -> bool {
    (file.starts_with("xtask/src/") && file.ends_with("_tests.rs")) || FOR_TESTS.contains(&file)
}

fn is_of_a_crate(file: &str) -> bool {
    (file.starts_with("crates/") || file.starts_with("bins/")) && file.ends_with(".rs")
}

fn is_a_crates_test(file: &str) -> bool {
    is_of_a_crate(file)
        && (file.ends_with("_tests.rs") || file.ends_with("/tests.rs") || file.contains("/tests/"))
}

/// The lines of `text`, which is `file`, that start `git` by name where they may not, and what to do instead: test code
/// anywhere, and what ships of a crate or a program outside `SHIPS_GIT`.
fn git_in_the_callers_repository(file: &str, text: &str) -> Vec<(usize, &'static str)> {
    const CALL: &str = "Command::new(\"git\")";
    const BARE: &str = "Command::new(git)";
    if file == GIT_HELPER || !text.contains(CALL) {
        return Vec::new();
    }
    let unquoted = text.replace(CALL, BARE);
    let lines = |code: &str| -> Vec<usize> {
        code.lines().enumerate().filter(|(_, line)| line.contains(BARE)).map(|(at, _)| at + 1).collect()
    };
    let in_tests = lines(&test_code(file, &unquoted));
    if !is_of_a_crate(file) {
        let instead = "start it with `crate::test_programs::program(\"git\")`";
        return in_tests.into_iter().map(|line| (line, instead)).collect();
    }
    let all = lines(&blank_literals(&strip_comments_preserving_newlines(&unquoted)));
    all.into_iter()
        .filter_map(|line| match in_tests.contains(&line) {
            true => Some((line, "start it with `weft_testkit::git(folder)`")),
            false if SHIPS_GIT.contains(&file) => None,
            false => Some((
                line,
                "go through `bins/cli/src/git.rs` or `crates/adapters/git`, which take them away",
            )),
        })
        .collect()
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
