use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{apart_from_the_commit, shape, what_git_tells_a_hook};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "xtask-tools-lib-{label}-{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(dir.join("tools/lib")).unwrap();
    std::fs::create_dir_all(dir.join("tools/factory")).unwrap();
    dir
}

#[test]
fn passes_the_repos_own_tools_lib() {
    assert_eq!(shape(&repo_root()), Vec::<String>::new());
}

#[test]
fn catches_a_syntax_error_in_tools_lib() {
    let root = temp_dir("syntax");
    std::fs::write(root.join("tools/lib/broken.sh"), "if true\n  echo hi\n").unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("bash -n failed"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn catches_a_failing_tools_lib_test_script() {
    let root = temp_dir("failing-test");
    std::fs::write(root.join("tools/lib/ok.sh"), "echo ok\n").unwrap();
    std::fs::write(
        root.join("tools/lib/ok_test.sh"),
        "#!/usr/bin/env bash\necho 'deliberate failure' >&2\nexit 1\n",
    )
    .unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("ok_test.sh"), "{found:?}");
    assert!(found[0].contains("deliberate failure") || found[0].contains("exited"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_passing_tools_lib_test_script_is_silent() {
    let root = temp_dir("passing-test");
    std::fs::write(root.join("tools/lib/helper.sh"), "true\n").unwrap();
    std::fs::write(root.join("tools/lib/helper_test.sh"), "#!/usr/bin/env bash\nexit 0\n").unwrap();
    assert_eq!(shape(&root), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn catches_a_failing_test_of_a_factory_script() {
    let root = temp_dir("factory-test");
    std::fs::write(root.join("tools/factory/ok_test.py"), "print('fine')\n").unwrap();
    std::fs::write(root.join("tools/factory/bad_test.py"), "raise SystemExit('deliberate failure')\n")
        .unwrap();
    let found = shape(&root);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("bad_test.py") && found[0].contains("deliberate failure"), "{found:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// `usage_test.py`, run by the commit hook, put its made-up files in the index of the commit, and in a linked worktree its
/// commit on the branch.
#[test]
fn a_test_that_makes_a_repository_leaves_the_one_being_committed_to_alone() {
    let root = temp_dir("commit");
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"];
        let mut git = Command::new("git");
        git.args(who).args(["-c", "core.hooksPath=/dev/null"]).args(args).current_dir(&root);
        let done = apart_from_the_commit(&mut git, &what_git_tells_a_hook().unwrap()).output().unwrap();
        assert!(done.status.success(), "{args:?}: {}", String::from_utf8_lossy(&done.stderr));
        String::from_utf8_lossy(&done.stdout).into_owned()
    };
    git(&["init", "-q"]);
    let test = root.join("tools/factory/makes_a_repository_test.sh");
    let script = "set -e\nhere=$(mktemp -d)\ntrap 'rm -rf \"$here\"' EXIT\ncd \"$here\"\ngit init -q\necho theirs > theirs\ngit add .\n\
                  git -c user.name=b -c user.email=b@example.com -c commit.gpgsign=false commit -qm theirs\n";
    std::fs::write(&test, script).unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "ours"]);
    let state = || (git(&["log", "--format=%s"]), git(&["ls-files"]), git(&["config", "core.bare"]));
    let before = state();
    let mut run = Command::new("bash");
    // As git sets them for the hook of a commit in a linked worktree.
    run.arg(&test).env("GIT_DIR", root.join(".git")).env("GIT_INDEX_FILE", root.join(".git/index"));
    let done = apart_from_the_commit(&mut run, &what_git_tells_a_hook().unwrap()).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    assert_eq!(state(), before);
    let _ = std::fs::remove_dir_all(&root);
}
