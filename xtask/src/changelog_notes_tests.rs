// For the times of #769 alone.
//! `tools/lib/changelog.sh`, on made-up histories.

use super::repo::{CHANGELOG, Repo};

const SECTION: &str = "## 0.2.0 (2026-12-24)\n\n- Both (#1, #2).\n- What waited.\n";

/// `CHANGELOG` with `section` in it, and nothing left waiting.
fn released(section: &str) -> String {
    CHANGELOG.replace("- Waiting.\n\n", &format!("{section}\n"))
}

/// Two pull requests merged and released as 0.2.0 from a branch of its own, a third merged meanwhile from a branch as
/// old as they are, and the release's section brought back after it.
fn two_releases(name: &str) -> Repo {
    let repo = Repo::new(name);
    for (branch, note) in
        [("a", "Changelog: A goes."), ("b", "Say b\n\nChangelog: B goes."), ("c", "Changelog: C goes.")]
    {
        repo.branch(branch, "v0.1.0", &[note]);
    }
    repo.merge("main", 1, "a");
    repo.merge("main", 2, "b");
    repo.git(&["checkout", "-q", "-b", "release/v0.2.0"]);
    repo.write("CHANGELOG.md", &released(SECTION));
    repo.commit("Write 0.2.0's section");
    repo.git(&["tag", "v0.2.0"]);
    repo.merge("main", 3, "c");
    repo.merge("main", 4, "release/v0.2.0");
    repo
}

#[test]
fn branches_with_a_note_each_never_conflict_and_each_note_is_in_one_release() {
    // `merge` fails on a conflict.
    let repo = two_releases("releases");
    let (first, _) = repo.script(&["list", "v0.1.0", "v0.2.0"]);
    let with = "## Pull requests in v0.1.0..v0.2.0 with a note\n\n- #1 Title of a\n  - A goes.\n- #2 Title of b\n  \
                - B goes.\n\n## Pull requests with no note\n\n";
    assert_eq!(first, with);
    let (second, _) = repo.script(&["list", "v0.2.0", "main"]);
    let with = "## Pull requests in v0.2.0..main with a note\n\n- #3 Title of c\n  - C goes.\n\n## Pull requests with \
                no note\n\n- #4 Title of release/v0.2.0\n";
    assert_eq!(second, with);
}

#[test]
fn a_later_commit_puts_a_note_right_and_only_a_line_of_its_own_is_one() {
    let repo = Repo::new("replaces");
    let messages = [
        "Changelog: Wrong.",
        "Changelog: Also wrong.\nChangelog: replaces\nChangelog: Right, with $(touch ran) and `touch ran`.",
        "More\n\n  Changelog: indented\nSee Changelog: in the middle\nChangelog:\nChangelog:   ",
        "Changelog: And more.\r",
    ];
    repo.branch("a", "main", &messages);
    let (own, _) = repo.script(&["own", "main", "a"]);
    assert_eq!(own, "Right, with $(touch ran) and `touch ran`.\nAnd more.\n");
    assert!(!repo.dir.join("ran").exists());
    repo.commit("Changelog: replaces");
    assert_eq!(repo.script(&["own", "main", "a"]).0, "");
    repo.merge("main", 1, "a");
    let (list, _) = repo.script(&["list", "v0.1.0", "main"]);
    assert!(list.ends_with("with no note\n\n- #1 Title of a\n"), "{list}");
}

#[test]
fn a_pull_request_inside_another_keeps_its_note_and_one_without_any_is_still_listed() {
    let repo = Repo::new("inside");
    repo.branch("outer", "main", &["Changelog: Outer."]);
    repo.branch("inner", "outer", &["Changelog: Inner."]);
    repo.merge("outer", 1, "inner");
    repo.merge("main", 2, "outer");
    repo.commit("Straight to main\n\nChangelog: Loose.");
    let (list, _) = repo.script(&["list", "v0.1.0", "main"]);
    assert!(list.contains("- #1 Title of inner\n  - Inner.\n- #2 Title of outer\n  - Outer.\n\n"), "{list}");
    let loose =
        format!("## Notes in no pull request\n\n- {}: Loose.\n", &repo.git(&["rev-parse", "main"])[..10]);
    assert!(list.ends_with(&loose), "{list}");
}

#[test]
fn a_release_names_each_pull_request_with_a_note_and_none_from_another() {
    let repo = two_releases("check");
    repo.git(&["checkout", "-q", "v0.2.0"]);
    let check = |section: &str| {
        repo.write("CHANGELOG.md", &released(section));
        repo.script(&["check", "0.2.0", "v0.1.0", "HEAD"])
    };
    assert_eq!(check(SECTION), (String::new(), Some(0)));
    let (said, code) = check("## 0.2.0 (2026-12-24)\n\n- Only one (#1). See #2.\n");
    assert!(said.contains("leaves out #2 (Title of b)") && !said.contains("#1"), "{said}");
    assert_eq!(code, Some(1));
    let (said, code) = check("## 0.2.0 (2026-12-24)\n\n- All (#1), (#2) and one too many (#3).\n");
    assert!(said.contains("names #3, which was not merged in v0.1.0..HEAD"), "{said}");
    assert_eq!((said.lines().count(), code), (1, Some(1)));
    assert_ne!(check("").1, Some(0), "a version with no section");
}

#[test]
fn a_clone_that_cannot_tell_says_so() {
    let repo = two_releases("shallow");
    assert_eq!(repo.script(&["list", "v9.9.9", "main"]).1, Some(2));
    let (said, code) = repo.shallow("c", "1").script(&["own", "origin/main", "HEAD"]);
    assert!(said.contains("too shallow"), "{said}");
    assert_eq!(code, Some(2));
}
