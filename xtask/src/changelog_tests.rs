use crate::test_programs::program;
use std::path::{Path, PathBuf};

use super::{FILE, problems, promised};

fn changed(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}

const TWO_RELEASES: &str = "# Changelog\n\nIntro.\n\n## Unreleased\n\n- Next thing.\n\n## 0.2.0 (2027-01-04)\n\n\
                            - Second.\n- Also second.\n\n### Fixed\n\n- A fix.\n\n## 0.1.0 (2026-12-20)\n\n- First.\n";

#[test]
fn a_changelog_with_unreleased_first_and_dated_releases_has_the_right_shape() {
    assert!(problems(TWO_RELEASES).is_empty(), "{:?}", problems(TWO_RELEASES));
    assert!(problems("## Unreleased\n\n## 0.3.0-rc.1 (2027-02-01)\n").is_empty());
}

#[test]
fn a_changelog_without_unreleased_first_or_with_an_undated_release_is_refused() {
    assert_eq!(problems("## 0.1.0 (2026-12-20)\n").len(), 1);
    assert_eq!(problems("## Unreleased\n\n## 0.1.0\n").len(), 1);
    assert_eq!(problems("## Unreleased\n\n## Unreleased\n").len(), 1);
    assert_eq!(problems("## Unreleased\n\n## 0.1 (2026-12-20)\n").len(), 1);
    assert_eq!(problems("## Unreleased\n\n## 0.1.0 (20 December 2026)\n").len(), 1);
}

#[test]
fn the_repositorys_own_changelog_has_the_right_shape() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    assert!(super::shape(&root).is_empty(), "{:?}", super::shape(&root));
}

#[test]
fn a_changed_scenario_or_operation_is_a_promise_and_nothing_else_is() {
    let what = promised(&changed(&["specs/features/env.feature", "bins/cli/src/main.rs"])).unwrap();
    assert_eq!(what, "specs/features/env.feature changed what users are promised");
    let what =
        promised(&changed(&["crates/contracts/src/catalog_tokens.rs", "specs/features/dashboard/a.feature"]));
    assert!(what.unwrap().contains("and 1 more"));
    let others =
        [FILE, "crates/contracts/src/catalog_tests.rs", "specs/tla/a.tla", "crates/contracts/src/env.rs"];
    assert_eq!(promised(&changed(&others)), None);
}

/// Runs one of `tools/`'s scripts with `args`, answering its output and whether it succeeded.
fn tool(script: &str, args: &[&str]) -> (String, String, bool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let ran = program("sh").arg(root.join("tools").join(script)).args(args).output().unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    (text(&ran.stdout), text(&ran.stderr), ran.status.success())
}

/// A file holding `text` in a folder of its own, which goes when the test does.
struct Scratch {
    dir: PathBuf,
    file: String,
}

impl Scratch {
    fn to_str(&self) -> Option<&str> {
        Some(&self.file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.dir));
    }
}

fn scratch(name: &str, text: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!("xtask-changelog-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("file");
    std::fs::write(&path, text).unwrap();
    Scratch { file: path.to_string_lossy().into_owned(), dir }
}

#[test]
fn release_notes_are_the_named_releases_lines_and_nothing_else() {
    let file = scratch("notes", TWO_RELEASES);
    let (notes, _, ok) = tool("release-notes.sh", &["0.2.0", file.to_str().unwrap()]);
    assert!(ok);
    assert_eq!(notes, "\n- Second.\n- Also second.\n\n### Fixed\n\n- A fix.\n\n");
    let (notes, _, ok) = tool("release-notes.sh", &["0.1.0", file.to_str().unwrap()]);
    assert!(ok);
    assert_eq!(notes, "\n- First.\n");
}

#[test]
fn a_rehearsals_notes_are_what_has_not_been_released_yet() {
    let file = scratch("unreleased", TWO_RELEASES);
    let (notes, _, ok) = tool("release-notes.sh", &["Unreleased", file.to_str().unwrap()]);
    assert!(ok);
    assert_eq!(notes, "\n- Next thing.\n\n");
}

/// Whether a release of a commit whose changelog is `text` may start with `released` already out, and what it says.
fn may_follow(name: &str, text: &str, released: &[&str]) -> (String, bool) {
    let file = scratch(name, text);
    let (said, _, ok) = tool("lib/release-before.sh", &[&[file.to_str().unwrap()], released].concat());
    (said, ok)
}

/// 0.1.10 and 0.1.11 were released from branches of their own that nobody merged back, so `main` still had all they
/// shipped under `## Unreleased`, and the next release would have announced it again.
#[test]
fn a_release_refuses_a_changelog_without_the_release_before_it() {
    let main = "## Unreleased\n\n- Shipped in 0.1.11.\n\n## 0.1.9 (2026-12-21)\n\n- Ninth.\n";
    let (said, ok) = may_follow("behind", main, &["v0.1.9", "v0.1.11", "v0.1.10"]);
    assert!(!ok);
    assert!(said.starts_with("::error::v0.1.11 is released"), "{said}");
    assert!(said.contains("git merge v0.1.11"), "it says how to bring the section back: {said}");
}

#[test]
fn a_release_follows_a_changelog_that_has_the_release_before_it() {
    assert!(may_follow("has", TWO_RELEASES, &["v0.1.0", "v0.2.0"]).1);
    let final_one = "## Unreleased\n\n## 0.10.0 (2027-03-01)\n\n- Tenth.\n";
    let (said, ok) = may_follow("order", final_one, &["v0.9.0", "v0.10.0", "v0.10.0-rc.1", "v0.2.0"]);
    assert!(ok, "0.10.0 comes after 0.9.0 and after its own candidate: {said}");
}

#[test]
fn the_newest_release_that_is_out_is_named_by_its_tag() {
    let tags = ["newest", "v0.9.0", "v0.10.0", "v0.10.0-rc.1", "nightly"];
    let (tag, _, ok) = tool("lib/release-before.sh", &tags);
    assert!(ok);
    assert_eq!(tag, "v0.10.0\n");
    assert_eq!(tool("lib/release-before.sh", &["newest"]), (String::new(), String::new(), true));
}

#[test]
fn the_very_first_release_has_none_before_it() {
    let (said, ok) = may_follow("first", "## Unreleased\n\n## 0.1.0 (2026-12-20)\n\n- First.\n", &[]);
    assert!(ok, "{said}");
}

#[test]
fn release_notes_refuse_a_version_the_changelog_has_no_section_for() {
    let file = scratch("none", TWO_RELEASES);
    let (notes, why, ok) = tool("release-notes.sh", &["0.3.0", file.to_str().unwrap()]);
    assert!(!ok);
    assert!(notes.is_empty());
    assert!(why.contains("no section for 0.3.0"), "{why}");
    let (_, _, ok) = tool("release-notes.sh", &["0.2", file.to_str().unwrap()]);
    assert!(!ok, "0.2 is not 0.2.0");
}

/// What a release ships was walked as people use it (docs/e2e.md, "The walk"): asked in the first job, before anything
/// is built, with the scripts and the record among the few files that job checks out. What the job answers is held in
/// `workflows_first_job_tests.rs`, and what it asks GitHub in `tools/lib/release-walk_test.sh`.
#[test]
fn a_release_asks_first_whether_what_it_ships_was_walked() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let workflow = std::fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
    let (first, _) = workflow.split_once("\n  build-linux:").unwrap();
    for asked in [
        "\n            tools/lib/release-walk.sh\n",
        "\n            tools/walk/walked.sh\n",
        "\n            tools/walk/recorded/walked\n",
        "tools/lib/release-walk.sh \"$UNWALKED\"",
        "tools/walk/walked.sh note \"$UNWALKED\" >> notes/NOTES.md",
    ] {
        assert!(first.contains(asked), "the first job has no {asked}");
    }
}

/// And what it asks says no where it should: the walk's own tests of both, which it runs before it starts anything and no workflow walks.
#[test]
fn what_a_release_asks_of_the_walk_passes_its_own_tests() {
    let walk = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/walk");
    let why = "the walk runs the real programs, which takes root, /proc and GNU's stat and touch";
    let mut tests = vec!["walked.test.mjs", "record.test.mjs"];
    tests.retain(|test| *test != "walked.test.mjs" || !crate::tools_lib::left_out_on_a_mac(test, why));
    let tests = tests.iter().map(|test| walk.join(test));
    let ran = program("node").arg("--test").args(tests).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stdout));
}

#[test]
fn the_cla_check_lets_the_repositorys_own_in_and_others_once_signed() {
    let scratch = scratch("cla", "# who signed\noctocat\n  Mona-Lisa \n");
    let file = scratch.to_str().unwrap();
    assert!(tool("cla-check.sh", &["someone", "MEMBER", file]).2);
    assert!(tool("cla-check.sh", &["someone", "OWNER", file]).2);
    assert!(tool("cla-check.sh", &["octocat", "FIRST_TIME_CONTRIBUTOR", file]).2);
    assert!(
        tool("cla-check.sh", &["mona-lisa", "CONTRIBUTOR", file]).2,
        "logins are the same whatever their case"
    );
    let (said, _, ok) = tool("cla-check.sh", &["someone", "NONE", file]);
    assert!(!ok);
    assert!(said.contains("someone has not signed CLA.md"), "{said}");
}

#[test]
fn the_cla_check_matches_a_login_whole_and_refuses_what_is_not_a_login() {
    let scratch = scratch("whole", "octocat\n# mallory\n");
    let file = scratch.to_str().unwrap();
    assert!(!tool("cla-check.sh", &["octo", "NONE", file]).2, "a part of a signed login is not signed");
    assert!(!tool("cla-check.sh", &["mallory", "NONE", file]).2, "a comment is not a signature");
    assert!(!tool("cla-check.sh", &["dependabot[bot]", "NONE", file]).2);
    assert!(!tool("cla-check.sh", &["", "MEMBER", file]).2);
}
