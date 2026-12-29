//! The changelog's gate before a push: `.githooks/pre-push` asks it of each commit that is pushed, and `cargo xtask check`
//! of the one checked out. CI's plan job asks it of the pull request, and what puts a red one right there is a commit
//! that starts all of CI again: 17 pull requests from 24 to 29 December 2026.

use std::path::Path;

use super::gate::{Change, git, hold};
use crate::Result;

/// The gate's own no. Every other error of it is git's, which could not say.
#[derive(Debug)]
pub(crate) struct Refused(pub(super) String);

impl std::fmt::Display for Refused {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        to.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The exit code of `xtask` for a [`Refused`]: cargo, a shell or a failure of another kind ends in none of this number, so
/// the hook refuses a push for this alone.
pub(crate) const REFUSED: u8 = 3;

/// Refuses the commit `sha` when the gate does. Where git cannot say what it brings to `origin/main`, `say` gets that in
/// one line, and it passes: CI has the history, and asks.
pub(crate) fn ask(root: &Path, sha: &str, say: &dyn Fn(&str)) -> Result {
    match hold(root, Change::Pushed { base: "origin/main", sha }) {
        Err(why) if !why.is::<Refused>() => {
            let why = why.to_string().split_whitespace().collect::<Vec<_>>().join(" ");
            say(&format!("the changelog's note was not checked here, and CI will: {why}"));
            Ok(())
        }
        answer => answer,
    }
}

/// [`ask`] of what is checked out, once all of it is committed: until then its note may come with the next commit. Not
/// `on_github`, where the plan job asks.
pub(crate) fn here(root: &Path, on_github: bool, say: &dyn Fn(&str)) -> Result {
    if on_github || !git(root, &["status", "--porcelain"])?.is_empty() {
        return Ok(());
    }
    ask(root, "HEAD", say)
}

#[cfg(test)]
#[path = "changelog_push_tests.rs"]
mod tests;
