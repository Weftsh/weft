//! `git` as the CLI runs it, in a folder that may be someone else's: a clone, a download, a dependency. Git takes its
//! settings from the repository it finds there, and some of them name programs it runs. A clone brings no `.git/config`
//! along, but a repository can commit, as ordinary files, a bare repository of its own, which git takes for one inside
//! that folder, settings and all. So git is started here alone, and told to take no such repository and to run no
//! monitor and no hook whatever the folder says. Nor does it ask another repository than the folder's: a hook's caller
//! has variables that name one, and git heeds them before the folder it is told of.

use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

/// Of the variables git lists, those that hand it settings and name no repository: a person who gives a
/// `core.excludesFile` so has files that `weft deploy --folder` is not to send.
const SETTINGS: [&str; 2] = ["GIT_CONFIG_PARAMETERS", "GIT_CONFIG_COUNT"];

/// The variables that say which repository git works in, as git itself lists them. None where there is no git to run:
/// what is asked of it next says so.
static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let told = Command::new("git").args(["rev-parse", "--local-env-vars"]).output();
    let told = told.map(|told| String::from_utf8_lossy(&told.stdout).into_owned()).unwrap_or_default();
    told.lines().filter(|name| !SETTINGS.contains(name)).map(str::to_owned).collect()
});

/// `git` in `folder`, in the repository that is there, running nothing the folder names.
pub(crate) fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    for name in NAMES.iter() {
        git.env_remove(name);
    }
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

#[cfg(test)]
#[path = "git_tests.rs"]
mod tests;
