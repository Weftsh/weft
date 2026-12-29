use super::super::gate::{Change, hold};
use super::super::repo::{CHANGELOG, Repo};
use super::{REFUSED, Refused, ask, here};

const SHOP: &str = "tools/walk/areas/shop.mjs";

/// What the gate says of the commit `sha`, whatever is checked out.
fn pushed(repo: &Repo, sha: &str) -> Result<(), String> {
    hold(&repo.dir, Change::Pushed { base: "main", sha }).map_err(|why| {
        assert!(why.is::<Refused>(), "git could not tell: {why}");
        why.to_string()
    })
}

/// What a question answers and says, on a line each. An answer that refuses is one of the gate's.
fn said(question: impl FnOnce(&dyn Fn(&str)) -> crate::Result) -> (Result<(), String>, Vec<String>) {
    let lines = std::cell::RefCell::new(Vec::new());
    let answer = question(&|line: &str| lines.borrow_mut().push(line.to_owned()));
    let answer = answer.map_err(|why| {
        assert!(why.is::<Refused>(), "{why}");
        why.to_string()
    });
    (answer, lines.into_inner())
}

/// A repository with a step to walk, whose `origin/main` is its `main`.
fn cloned(name: &str) -> Repo {
    let repo = Repo::new(&format!("push-{name}"));
    repo.write(SHOP, "await step(\"a page is served\", async () => {});\n");
    repo.commit("The walk");
    fetched(&repo);
    repo
}

fn fetched(repo: &Repo) {
    repo.git(&["update-ref", "refs/remotes/origin/main", "main"]);
}

#[test]
fn a_push_without_its_note_is_refused_until_the_commit_the_message_proposes() {
    let repo = cloned("note");
    repo.branch("mine", "main", &["No note"]);
    repo.git(&["checkout", "-q", "main"]);
    let why = pushed(&repo, "mine").unwrap_err();
    assert!(why.contains("specs/features/mine.feature changed") && why.contains("--allow-empty"), "{why}");
    repo.git(&["checkout", "-q", "mine"]);
    let without = repo.git(&["rev-parse", "HEAD"]);
    repo.commit("Changelog: Mine.\nNot walked: made up");
    repo.git(&["checkout", "-q", "main"]);
    assert_eq!(pushed(&repo, "mine"), Ok(()));
    assert!(pushed(&repo, &without).is_err(), "the commit that is pushed, not the branch it is of");
}

#[test]
fn a_push_that_names_no_step_is_refused_until_a_newer_commit_names_one() {
    let repo = cloned("step");
    repo.branch("mine", "main", &["Changelog: Mine.\nWalk: shop: a cart"]);
    repo.git(&["checkout", "-q", "main"]);
    assert!(pushed(&repo, "mine").unwrap_err().contains("has no step `a cart`"));
    repo.git(&["checkout", "-q", "mine"]);
    repo.commit("Walk: shop: a page is served");
    repo.git(&["checkout", "-q", "main"]);
    assert_eq!(pushed(&repo, "mine"), Ok(()));
}

#[test]
fn what_is_said_of_a_push_is_read_from_its_commit_and_not_from_what_is_checked_out() {
    let repo = cloned("apart");
    repo.branch("mine", "main", &[]);
    repo.write(SHOP, "await step(\"a cart is kept\", async () => {});\n");
    repo.commit("Changelog: Mine.\nWalk: shop: a cart is kept");
    repo.branch("bad", "main", &["No note"]);
    // Checked out: a branch the gate refuses, with files of nobody's commit.
    repo.write("specs/features/loose.feature", "loose");
    repo.write("CHANGELOG.md", "none");
    assert_eq!(pushed(&repo, "mine"), Ok(()), "with a step that only its own commit has");
    assert!(pushed(&repo, "bad").unwrap_err().starts_with("specs/features/bad.feature changed what"));
}

#[test]
fn the_changelog_of_a_push_is_its_commits_too() {
    let repo = cloned("file");
    let released = CHANGELOG.replace("First.", "First (#1).");
    repo.write("CHANGELOG.md", &released);
    repo.commit("A release from notes");
    repo.git(&["checkout", "-q", "-b", "writes"]);
    repo.write("CHANGELOG.md", &released.replace("- Waiting.", "- Waiting.\n- Mine."));
    repo.commit("A line");
    repo.git(&["checkout", "-q", "-b", "release", "main"]);
    let section = "## 0.2.0 (2026-12-25)\n\n- More.\n\n## 0.1.0 (";
    repo.write("CHANGELOG.md", &released.replace("## 0.1.0 (", section));
    repo.commit("0.2.0's section");
    assert!(pushed(&repo, "writes").unwrap_err().contains("Only a release writes CHANGELOG.md"));
    repo.git(&["checkout", "-q", "writes"]);
    assert_eq!(pushed(&repo, "release"), Ok(()));
}

#[test]
fn a_scenario_whose_name_git_would_quote_is_seen() {
    let repo = cloned("quoted");
    repo.branch("é", "main", &["No note"]);
    assert!(pushed(&repo, "é").unwrap_err().starts_with("specs/features/é.feature changed"));
}

#[test]
fn check_asks_about_what_is_committed_here_and_not_on_github() {
    let repo = cloned("here");
    let asked = |on_github: bool| said(|say| here(&repo.dir, on_github, say));
    assert_eq!(asked(false), (Ok(()), vec![]), "nothing that origin/main has not");
    repo.branch("mine", "main", &["No note"]);
    assert!(asked(false).0.unwrap_err().contains("specs/features/mine.feature changed"));
    assert_eq!(asked(true), (Ok(()), vec![]), "the plan job asks");
    repo.write("a.txt", "a");
    assert_eq!(asked(false), (Ok(()), vec![]), "the note may come with the next commit");
    repo.commit("Changelog: Mine.\nWalk: shop: a page is served");
    assert_eq!(asked(false), (Ok(()), vec![]));
}

#[test]
fn where_git_cannot_say_what_the_branch_brings_one_line_says_so_and_it_passes() {
    let not_checked = |repo: &Repo, name: &str| {
        for (answer, lines) in
            [said(|say| here(&repo.dir, false, say)), said(|say| ask(&repo.dir, "HEAD", say))]
        {
            assert_eq!(answer, Ok(()), "{name}");
            assert_eq!(lines.len(), 1, "{name}: {lines:?}");
            assert!(lines[0].contains("not checked") && !lines[0].contains('\n'), "{name}: {lines:?}");
        }
    };
    let repo = Repo::new("push-no-ref");
    repo.branch("mine", "main", &["No note"]);
    not_checked(&repo, "no origin/main");
    // A clone cut so short that the two have no commit in common.
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("Main goes on");
    not_checked(&repo.shallow("mine", "1"), "no common commit");
    // And one where they have, with a commit behind it that the clone was cut at.
    repo.git(&["checkout", "-q", "mine"]);
    repo.commit("Second");
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge main", "main"]);
    not_checked(&repo.shallow("mine", "2"), "cut behind");
}

/// `tools/factory/merge.py` fetches `main` by its commit, so `origin/main` can be older than the `main` it joins with.
#[test]
fn check_passes_what_the_merger_joined_with_a_main_newer_than_origins() {
    let repo = cloned("joined");
    repo.branch("mine", "main", &["Changelog: Mine.\nWalk: shop: a page is served"]);
    // Merged since: one that names a step, and one that takes that step away and promises nothing.
    repo.branch("first", "main", &[]);
    repo.write("tools/walk/areas/cart.mjs", "await step(\"a cart is kept\", async () => {});\n");
    repo.commit("Changelog: First.\nWalk: cart: a cart is kept");
    repo.merge("main", 1, "first");
    repo.git(&["checkout", "-q", "-b", "second", "main"]);
    repo.write("tools/walk/areas/cart.mjs", "await step(\"a cart stays\", async () => {});\n");
    repo.commit("Another name for it");
    repo.merge("main", 2, "second");
    // Joined as the merger does it.
    repo.git(&["checkout", "-q", "--detach", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Joined for a check", "mine"]);
    assert_eq!(said(|say| here(&repo.dir, false, say)), (Ok(()), vec![]));
    // What the plan job would refuse is refused there too, whatever the others' notes say.
    repo.branch("bad", "main~2", &["No note"]);
    repo.git(&["checkout", "-q", "--detach", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Joined for a check", "bad"]);
    let (answer, _) = said(|say| here(&repo.dir, false, say));
    assert!(answer.unwrap_err().contains("specs/features/bad.feature changed"));
}

/// The hook tells a refusal from every other way the command can end by this number alone.
#[test]
fn the_hook_knows_a_refusal_by_its_exit_code() {
    let hook = include_str!("../../.githooks/pre-push");
    assert!(hook.contains("cargo xtask pushed \"$sha\""));
    assert!(hook.contains(&format!("\nrefusal={REFUSED}\n")));
}
