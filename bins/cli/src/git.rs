//! `git` as the CLI runs it, in a folder that may be someone else's: a clone, a download, a dependency. Git takes its
//! settings from the repository it finds there, and some of them name programs it runs. A clone brings no `.git/config`
//! along, but a repository can commit, as ordinary files, a bare repository of its own, which git takes for one inside
//! that folder, settings and all. So git is started here alone, and told to take no such repository and to run no
//! monitor and no hook whatever the folder says.

use std::path::Path;
use std::process::Command;

/// `git` in `folder`, running nothing the folder names.
pub(crate) fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(folder);
    for set in ["safe.bareRepository=explicit", "core.fsmonitor=false", "core.hooksPath=/dev/null"] {
        git.args(["-c", set]);
    }
    git
}

/// What a git command prints in `folder`, when it succeeds and prints anything.
pub(crate) fn printed(folder: &Path, args: &[&str]) -> Option<String> {
    let output = git(folder).args(args).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}
