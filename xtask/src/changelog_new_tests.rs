use super::super::repo::Repo;
use super::told;
use crate::test_programs::program;

const SHOP: &str = "await step(\"a page is served\", f);\nawait step(\"a cart is kept\", f);\n";

/// `main` with the walk's area `shop`, tagged `before`.
fn start(name: &str) -> Repo {
    let repo = Repo::new(&format!("new-{name}"));
    repo.write("tools/walk/areas/shop.mjs", SHOP);
    repo.commit("The walk");
    repo.git(&["tag", "before"]);
    repo
}

/// Merges a pull request of `messages` into `main`.
fn pull(repo: &Repo, number: u32, name: &str, messages: &[&str]) {
    repo.branch(name, "main", messages);
    repo.merge("main", number, name);
}

/// What the list has under each of its four headings.
fn groups(repo: &Repo, from: &str) -> [String; 4] {
    let text = told(&repo.dir, from, "main").unwrap();
    // The blank line before the next heading goes with it.
    let mut parts = text
        .split("\n## ")
        .skip(1)
        .map(|part| part.split_once("\n\n").map_or("", |(_, group)| group).to_owned());
    std::array::from_fn(|_| parts.next().unwrap())
}

#[test]
fn each_merge_is_in_the_first_group_that_fits() {
    let repo = start("groups");
    pull(&repo, 1, "card", &["Changelog: Pay.\nNot walked: a real card", "Walk: shop: a page is served"]);
    pull(&repo, 2, "old", &["Changelog: Old.\nChangelog: Older."]);
    pull(&repo, 3, "cart", &["Changelog: Cart.\nWalk: shop: a cart is kept\nWalk: shop: a page is served"]);
    pull(&repo, 4, "page", &["Changelog: Page.", "Walk: shop: a page is served"]);
    pull(&repo, 5, "quiet", &["Nothing for users\n\nWalk: shop: a page is served"]);
    repo.write("tools/walk/areas/shop.mjs", "await step(\"a page is served\", f);\n");
    repo.commit("Take a step away");
    let [by_hand, unsaid, gone, walked] = groups(&repo, "before");
    assert_eq!(
        by_hand,
        "- #1 Title of card\n  - Pay.\n  not walked: a real card\n  walked: shop: a page is served\n"
    );
    assert_eq!(unsaid, "- #2 Title of old\n  - Old.\n  - Older.\n");
    assert_eq!(
        gone,
        "- #3 Title of cart\n  - Cart.\n  gone: shop: a cart is kept (tools/walk/areas/shop.mjs has no step `a cart \
         is kept`)\n  walked: shop: a page is served\n"
    );
    assert_eq!(walked, "- #4 Title of page\n  - Page.\n  walked: shop: a page is served\n");
    // From a later commit on, what came before it is not listed.
    assert_eq!(groups(&repo, "main~3")[1..], [String::new(), String::new(), walked]);
}

#[test]
fn a_wrong_line_the_gate_forgave_is_not_listed() {
    let repo = start("forgiven");
    pull(&repo, 1, "typo", &["Changelog: A.\nWalk: shop: a paeg", "Walk: shop: a page is served"]);
    assert_eq!(
        groups(&repo, "before"),
        ["", "", "", "- #1 Title of typo\n  - A.\n  walked: shop: a page is served\n"]
    );
}

#[test]
fn a_pull_request_that_merged_an_older_main_is_listed() {
    let repo = start("older-main");
    repo.branch("a", "main", &["Changelog: A.\nNot walked: a real card"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("On main");
    repo.git(&["tag", "v0.2.0"]);
    repo.git(&["checkout", "-q", "a"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge main", "main"]);
    repo.merge("main", 1, "a");
    assert_eq!(groups(&repo, "v0.2.0")[0], "- #1 Title of a\n  - A.\n  not walked: a real card\n");
}

#[test]
fn a_commit_without_a_pull_request_is_a_group_of_its_own() {
    let repo = start("direct");
    repo.commit("Straight to main\n\nChangelog: Loose.\nNot walked: a real card");
    let id = repo.git(&["rev-parse", "main"]);
    let [by_hand, ..] = groups(&repo, "before");
    assert_eq!(by_hand, format!("- {} Straight to main\n  - Loose.\n  not walked: a real card\n", &id[..10]));
}

#[test]
fn what_is_gone_again_is_left_out() {
    let repo = start("gone");
    pull(&repo, 1, "a", &["Changelog: A."]);
    let merge = repo.git(&["rev-parse", "main"]);
    pull(&repo, 2, "b", &["Changelog: Wrong.", "Changelog: replaces"]);
    assert!(groups(&repo, "before")[1].contains("#1"));
    repo.git(&["checkout", "-q", "-b", "revert"]);
    repo.git(&["revert", "-m", "1", "--no-edit", &merge]);
    let revert = repo.git(&["rev-parse", "HEAD"]);
    repo.merge("main", 3, "revert");
    assert_eq!(groups(&repo, "before"), ["", "", "", ""]);
    repo.git(&["revert", "--no-edit", &revert]);
    assert_eq!(groups(&repo, "before")[1], "- #1 Title of a\n  - A.\n", "it is back");
}

#[test]
fn what_a_release_from_a_branch_had_is_not_new_after_it() {
    let repo = start("released");
    pull(&repo, 1, "a", &["Changelog: A."]);
    repo.git(&["checkout", "-q", "-b", "release"]);
    repo.commit("Changelog: Mended on the release's branch.");
    repo.git(&["tag", "v0.2.0"]);
    pull(&repo, 2, "b", &["Changelog: B."]);
    repo.merge("main", 3, "release");
    assert_eq!(groups(&repo, "v0.2.0")[1], "- #2 Title of b\n  - B.\n");
}

#[test]
fn a_commit_or_a_history_that_is_not_there_is_said() {
    let repo = start("unknown");
    pull(&repo, 1, "a", &["Changelog: A.", "More"]);
    let why = told(&repo.dir, "v9.9.9", "main").unwrap_err().to_string();
    assert_eq!(why, "git has no commit v9.9.9 here: fetch it first");
    let clone = repo.shallow("main", "1");
    let why = told(&clone.dir, "origin/a", "HEAD").unwrap_err().to_string();
    assert!(why.contains("too shallow"), "{why}");
}

#[test]
fn walk_sh_asks_xtask_and_ends_in_2_when_it_cannot_say() {
    let repo = start("script");
    repo.write("tools/walk.sh", include_str!("../../tools/walk.sh"));
    repo.write("tools/walk/as-caller.sh", include_str!("../../tools/walk/as-caller.sh"));
    repo.write("cargo", "#!/bin/sh\necho \"$@\"\n[ \"$3\" = before ] || exit 1\n");
    repo.git(&["add", "-A"]);
    for script in ["cargo", "tools/walk/as-caller.sh"] {
        let made = program("chmod").arg("+x").arg(repo.dir.join(script)).status().unwrap();
        assert!(made.success());
    }
    let new = |from: &str| {
        let mut walk = program("bash");
        walk.arg("tools/walk.sh").args(["new", from, "main"]).current_dir(&repo.dir);
        let ran = walk.env("WALK_CARGO", repo.dir.join("cargo")).output().unwrap();
        (String::from_utf8(ran.stdout).unwrap(), ran.status.code())
    };
    assert_eq!(new("before"), ("xtask walk-new before main\n".to_owned(), Some(0)));
    assert_eq!(new("v9.9.9").1, Some(2));
}
