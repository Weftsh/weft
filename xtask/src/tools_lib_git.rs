//! Static check: a script under `tools/` that makes or changes a git repository first forgets the variables that name
//! another. Git heeds `GIT_DIR` and `GIT_INDEX_FILE` before the folder it runs in, `git -C` included, and a commit hook
//! sets them, as `git rebase -x` does in a linked worktree: `tools/walk.sh` made 15 commits on its caller's branch
//! (#1541). A script's own test is left out: `super::command` starts it with none of them. A write in quotes is only text,
//! but where `sh -c`, `eval` or `trap` is given it (`tools_lib_quotes.rs`).

use regex_lite::Regex;

use super::quotes;

/// What makes a script reach only the repositories in the folders it names, on a line of its own.
const FORGETS: &str = "unset $(git rev-parse --local-env-vars)";

/// A command that makes a repository or writes to one: `git`, what may stand before its subcommand, and that. A word may
/// have quotes and a `$(...)` in it, and a line may go on after a `\`. The value of a long option is the next word, or
/// stands after its `=`.
fn writes() -> Result<Regex, regex_lite::Error> {
    const WORD: &str = r#"(?:"(?:[^"\\]|\\[\s\S])*"|'[^']*'|\$\([^()]*\)|\\[^\n]|[^\s"'\\;|&()])+"#;
    const GAP: &str = r"(?:[ \t]|\\\n)+";
    const TAKES_A_WORD: &str = "-[Cc]|--(?:git-dir|work-tree|namespace|config-env|attr-source)";
    Regex::new(&format!(
        r#"(?:^|[^\w.$-])git{GAP}(?:(?:(?:{TAKES_A_WORD}){GAP}{WORD}|-[pP]|--{WORD}){GAP})*(?:init|clone|add|commit|commit-tree|update-index|read-tree|worktree{GAP}add)(?:$|[\s;|&(){{}}<>"'`\\])"#
    ))
}

/// What is wrong with the script `rel`, whose `text` has no comments: its first such command has no `FORGETS` above it.
/// The one line mends every command below it, so no other is named.
pub(super) fn refused(rel: &str, text: &str) -> Option<String> {
    if rel.ends_with("_test.sh") {
        return None;
    }
    let writes = match writes() {
        Ok(writes) => writes,
        Err(error) => return Some(format!("what writes to a repository is no pattern: {error}")),
    };
    let text = quotes::code(text, "git");
    let found = writes.find(&text)?;
    // The match may begin with the end of the line before.
    let at = found.start() + found.as_str().find("git")?;
    let above = text.get(..at)?;
    if above.lines().any(|line| line.trim_end() == FORGETS) {
        return None;
    }
    Some(format!(
        "{rel}:{}: started by a hook or by `git rebase -x`, git would write to the caller's repository here, whatever \
         folder it is given: add under `set -...`\n    # shellcheck disable=SC2046\n    {FORGETS}",
        above.matches('\n').count() + 1
    ))
}

#[cfg(test)]
#[path = "tools_lib_git_tests.rs"]
mod tests;
