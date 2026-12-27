//! `git` for a test that makes a repository of its own: it heeds the variables that name one before the folder it runs
//! in, so a test started with them set, as a hook's are, committed to its caller's branch (#1533).

use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

use crate::TempDir;

/// The variables that say which repository git works in, as git itself lists them.
static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let told = Command::new("git").args(["rev-parse", "--local-env-vars"]).output().unwrap();
    assert!(told.status.success(), "{}", String::from_utf8_lossy(&told.stderr));
    String::from_utf8_lossy(&told.stdout).lines().map(str::to_owned).collect()
});

/// `git` in `folder`, which reaches no repository its caller's variables name, and has none of its caller's global and
/// system settings: with `commit.gpgsign` a commit asks for their signature, and the test fails when that cannot be had
/// (#1564). `cargo xtask check` refuses a test that starts git otherwise.
pub fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(folder);
    for name in NAMES.iter() {
        git.env_remove(name);
    }
    git.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null");
    git
}

/// Set in the copy of a test that `spares_the_callers_repository` starts.
const AGAIN: &str = "WEFT_GIT_OF_A_CALLER";

/// Holds that `commits`, which makes a repository in the folder it is given and commits a file there, leaves alone the
/// one its caller's variables name, and needs no signature its caller's settings ask for: runs the calling test, whose
/// full name is `test`, once more with them naming a repository made for this, and settings whose signer fails. A process
/// cannot safely set variables of its own.
pub fn spares_the_callers_repository(test: &str, commits: impl FnOnce(&Path)) {
    if std::env::var_os(AGAIN).is_some() {
        let own = TempDir::new("git-own");
        commits(own.path());
        assert_eq!(printed(own.path(), &["ls-files"]).lines().count(), 1, "the commit is in its own folder");
        return;
    }
    let callers = TempDir::new("git-callers");
    let at = callers.path();
    printed(at, &["init", "--quiet"]);
    std::fs::write(at.join("ours"), "ours").unwrap();
    printed(at, &["add", "."]);
    let who = ["-c", "user.name=a", "-c", "user.email=a@example.com"];
    printed(at, &[&who[..], &["commit", "--quiet", "-m", "ours"]].concat());
    let state = || (printed(at, &["log", "--all", "--format=%H %s"]), printed(at, &["ls-files", "--stage"]));
    let before = state();
    let settings = TempDir::new("git-settings");
    let signs = settings.path().join("gitconfig");
    std::fs::write(&signs, "[commit]\n\tgpgsign = true\n[gpg]\n\tprogram = false\n").unwrap();
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture", test])
        .envs([("GIT_DIR", at.join(".git")), ("GIT_INDEX_FILE", at.join(".git/index"))])
        .env("GIT_CONFIG_GLOBAL", &signs)
        .env(AGAIN, "1")
        .output()
        .unwrap();
    let said = [ran.stdout, ran.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    assert_eq!(state(), before, "the caller's repository was written to: {said}");
    assert!(ran.status.success() && said.contains(" 1 passed"), "{said}");
}

/// What `git args` prints in `folder`.
fn printed(folder: &Path, args: &[&str]) -> String {
    let ran = git(folder).args(args).output().unwrap();
    assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    String::from_utf8_lossy(&ran.stdout).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_that_commits_through_it_leaves_its_callers_repository_alone() {
        let name = "git::tests::a_test_that_commits_through_it_leaves_its_callers_repository_alone";
        spares_the_callers_repository(name, |folder| {
            std::fs::write(folder.join("theirs"), "theirs").unwrap();
            printed(folder, &["init", "--quiet"]);
            printed(folder, &["add", "."]);
            let who = ["-c", "user.name=b", "-c", "user.email=b@example.com"];
            printed(folder, &[&who[..], &["commit", "--quiet", "-m", "theirs"]].concat());
        });
    }
}
