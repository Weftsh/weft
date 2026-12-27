use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use weft_testkit::TempDir;

use super::printed;
use crate::folder::pack;

/// Set in the copy of a test that `again` starts: the folder its caller made for it.
const AGAIN: &str = "WEFT_CLI_GIT_OF_A_CALLER";

/// The folder the calling test was given, when it is the copy that `again` started.
fn given() -> Option<PathBuf> {
    std::env::var_os(AGAIN).map(PathBuf::from)
}

/// Runs the test of this file called `test` once more, with `folder` and `variables`: a process cannot safely set
/// variables of its own.
fn again<K: AsRef<OsStr>, V: AsRef<OsStr>>(test: &str, folder: &Path, variables: &[(K, V)]) {
    let ran = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture", &format!("git::tests::{test}")])
        .envs(variables.iter().map(|(name, value)| (name, value)))
        .env(AGAIN, folder)
        .output()
        .unwrap();
    let said = [ran.stdout, ran.stderr].map(|said| String::from_utf8_lossy(&said).into_owned()).concat();
    assert!(ran.status.success() && said.contains(" 1 passed"), "{said}");
}

/// A repository on `branch`, whose origin is `origin`, with `files` in it, and `tracked` of them in its index.
fn repository(branch: &str, origin: &str, files: &[(&str, &str)], tracked: &[&str]) -> TempDir {
    let folder = TempDir::new("cli-git");
    for (name, text) in files {
        std::fs::write(folder.path().join(name), text).unwrap();
    }
    let initial = format!("--initial-branch={branch}");
    let mut added = vec!["add", "--"];
    added.extend(tracked);
    for args in [&["init", "--quiet", &initial][..], &["remote", "add", "origin", origin], &added] {
        let ran = weft_testkit::git(folder.path()).args(args).output().unwrap();
        assert!(ran.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
    }
    folder
}

#[test]
fn asks_the_repository_of_the_folder_whatever_one_its_callers_variables_name() {
    if let Some(ours) = given() {
        let url = printed(&ours, &["config", "--get", "remote.origin.url"]);
        assert_eq!(url.as_deref(), Some("https://github.com/acme/ours"));
        let branch = printed(&ours, &["symbolic-ref", "--quiet", "--short", "HEAD"]);
        assert_eq!(branch.as_deref(), Some("ours"));
        // `.gitignore`, `kept.txt` and `new.txt`: by their rules it would be `secret.txt` and not `new.txt`.
        let files = packed(&ours);
        assert_eq!(files, ["build/.gitignore", "build/kept.txt", "build/new.txt"]);
        return;
    }
    let ours = repository(
        "ours",
        "https://github.com/acme/ours",
        &[(".gitignore", "secret.txt\n"), ("kept.txt", ""), ("new.txt", ""), ("secret.txt", "")],
        &["kept.txt"],
    );
    let theirs =
        repository("theirs", "https://github.com/acme/theirs", &[("secret.txt", "")], &["secret.txt"]);
    std::fs::write(theirs.path().join(".git/info/exclude"), "new.txt\n").unwrap();
    let git = theirs.path().join(".git");
    let named =
        [("GIT_DIR", git.clone()), ("GIT_INDEX_FILE", git.join("index")), ("GIT_CONFIG", git.join("config"))];
    again("asks_the_repository_of_the_folder_whatever_one_its_callers_variables_name", ours.path(), &named);
}

#[test]
fn heeds_the_settings_its_caller_gives_when_it_packs() {
    if let Some(folder) = given() {
        assert_eq!(packed(&folder), ["build/kept.txt"]);
        return;
    }
    let folder = repository(
        "main",
        "https://github.com/acme/ours",
        &[("kept.txt", ""), ("private.txt", "")],
        &["kept.txt"],
    );
    let rules = TempDir::new("cli-git-rules");
    let excludes = rules.path().join("ignore");
    std::fs::write(&excludes, "private.txt\n").unwrap();
    let excludes = excludes.display().to_string();
    let test = "heeds_the_settings_its_caller_gives_when_it_packs";
    let counted = [
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "core.excludesFile"),
        ("GIT_CONFIG_VALUE_0", &excludes),
    ];
    again(test, folder.path(), &counted);
    // As `git -c` hands them to what it starts, an alias among them.
    again(test, folder.path(), &[("GIT_CONFIG_PARAMETERS", format!("'core.excludesFile={excludes}'"))]);
}

#[test]
fn without_a_git_to_run_packs_a_plain_folder_and_refuses_a_checkout() {
    if let Some(folder) = given() {
        assert_eq!(packed(&folder.join("plain")), ["build/index.html"]);
        let refused = pack(&folder.join("checkout")).unwrap_err();
        assert!(refused.message.contains("git did not run"), "{}", refused.message);
        assert_eq!(printed(&folder, &["config", "--get", "remote.origin.url"]), None);
        return;
    }
    let folder = TempDir::new("cli-no-git");
    for inside in ["plain", "checkout/.git", "no-programs"] {
        std::fs::create_dir_all(folder.path().join(inside)).unwrap();
    }
    for file in ["plain/index.html", "checkout/index.html"] {
        std::fs::write(folder.path().join(file), "home").unwrap();
    }
    let path = [("PATH", folder.path().join("no-programs"))];
    again("without_a_git_to_run_packs_a_plain_folder_and_refuses_a_checkout", folder.path(), &path);
}

/// The paths `weft deploy --folder` sends of `folder`.
fn packed(folder: &Path) -> Vec<String> {
    let packed = pack(folder).unwrap();
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(packed.archive.as_slice()));
    let entries = archive.entries().unwrap();
    entries.map(|entry| entry.unwrap().path().unwrap().display().to_string()).collect()
}
