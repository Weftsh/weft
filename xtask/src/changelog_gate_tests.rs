use super::super::repo::{CHANGELOG, Repo};
use super::{Change, hold, not_a_releases, written_by_release};

/// What the gate says of the pull request `branch`, on the checkout GitHub makes of it.
fn merged(repo: &Repo, branch: &str) -> Result<(), String> {
    repo.git(&["checkout", "-q", "--detach", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", branch]);
    hold(&repo.dir, Change::Merged).map_err(|why| why.to_string())
}

fn since_main(repo: &Repo) -> Result<(), String> {
    hold(&repo.dir, Change::Since("main")).map_err(|why| why.to_string())
}

/// A repository whose `main` gained another pull request, with a note, after `mine` left it.
fn two(name: &str, mine: &[&str]) -> Repo {
    let repo = Repo::new(name);
    repo.branch("mine", "main", mine);
    repo.branch("other", "main", &["Changelog: Other."]);
    repo.merge("main", 1, "other");
    repo
}

#[test]
fn a_promise_needs_a_note_in_the_changes_own_commits() {
    let repo = two("others", &["No note"]);
    let why = merged(&repo, "mine").unwrap_err();
    assert!(why.starts_with("specs/features/mine.feature changed what users are promised"), "{why}");
    assert!(why.contains("git commit --allow-empty -m 'Changelog: <"), "it shows the command: {why}");
    repo.git(&["checkout", "-q", "mine"]);
    repo.git(&["merge", "-q", "-m", "Merge main", "main"]);
    assert!(since_main(&repo).is_err(), "main's note is not this branch's");
    assert!(merged(&repo, "mine").is_err());
    repo.git(&["checkout", "-q", "mine"]);
    repo.commit("Changelog: Mine.\nNot walked: made up");
    assert_eq!(since_main(&repo), Ok(()));
    assert_eq!(merged(&repo, "mine"), Ok(()));
}

#[test]
fn what_others_promised_since_asks_nothing_of_a_change_that_promises_nothing() {
    let repo = Repo::new("nothing");
    repo.git(&["checkout", "-q", "-b", "mine"]);
    repo.write("docs/a.md", "a");
    repo.commit("A page");
    repo.branch("other", "main", &["Changelog: Other."]);
    repo.merge("main", 1, "other");
    assert_eq!(merged(&repo, "mine"), Ok(()));
    repo.git(&["checkout", "-q", "mine"]);
    assert_eq!(since_main(&repo), Ok(()));
}

#[test]
fn a_push_to_main_is_asked_nothing() {
    assert!(Change::of_event(Some("push")).is_none());
    assert!(Change::of_event(Some("workflow_dispatch")).is_none());
    assert!(Change::of_event(None).is_none());
    assert!(matches!(Change::of_event(Some("pull_request")), Some(Change::Merged)));
    // Which of them it is, CI says; a plan told nothing asks nothing.
    let ci = include_str!("../../.github/workflows/ci.yml");
    assert!(ci.contains("cargo xtask plan --base \"$BASE\" --event \"$GITHUB_EVENT_NAME\" >"));
}

#[test]
fn a_clone_without_the_history_is_refused_and_not_passed() {
    let repo = two("cut", &["One", "Changelog: Mine."]);
    let clone = repo.shallow("mine", "1");
    let why = hold(&clone.dir, Change::Merged).unwrap_err().to_string();
    assert!(why.contains("git has no HEAD^1"), "{why}");
    let why = hold(&clone.dir, Change::Since("origin/main")).unwrap_err().to_string();
    assert!(why.contains("--unshallow"), "{why}");
    // Deep enough for the merge's parents, and not for where they met.
    repo.git(&["checkout", "-q", "-b", "merge", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "mine"]);
    let why = hold(&repo.shallow("merge", "2").dir, Change::Merged).unwrap_err().to_string();
    assert!(why.contains("too shallow"), "{why}");
}

const NAMES_ONE: &str = "# Changelog\n\n## Unreleased\n\n- Waiting.\n\n## 0.2.0 (2026-12-24)\n\n- Goes (#1).\n\n\
                         ## 0.1.0 (2026-12-20)\n\n- First.\n";

#[test]
fn a_line_under_unreleased_does_until_a_release_names_a_pull_request() {
    assert!(!written_by_release(CHANGELOG));
    assert!(!written_by_release(&CHANGELOG.replace("Waiting.", "Waiting (#1).")), "not a release's");
    assert!(!written_by_release(&CHANGELOG.replace("First.", "First (#one).")));
    assert!(written_by_release(NAMES_ONE));
    assert!(written_by_release(&CHANGELOG.replace("First.", "First (#1, #2).")));

    let repo = Repo::new("ways");
    repo.branch("old", "main", &["No note"]);
    repo.write("CHANGELOG.md", &CHANGELOG.replace("- Waiting.", "- Waiting.\n- Old."));
    repo.commit("A line");
    assert_eq!(merged(&repo, "old"), Ok(()), "as before, until the first release from notes");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("CHANGELOG.md", NAMES_ONE);
    repo.commit("0.2.0's section");
    let why = merged(&repo, "old").unwrap_err();
    assert!(why.contains("Only a release writes CHANGELOG.md") && why.contains("Changelog: <"), "{why}");
}

#[test]
fn only_a_releases_new_section_changes_the_changelog_then() {
    let new = "## 0.3.0 (2026-12-25)\n\n- More (#2).\n\n## 0.2.0 (";
    let released = NAMES_ONE.replace("## 0.2.0 (", new);
    assert_eq!(not_a_releases(NAMES_ONE, &released), None);
    assert_eq!(
        not_a_releases(NAMES_ONE, &released.replace("- Waiting.\n\n", "")),
        None,
        "it takes in what waited"
    );
    let refused = |is: &str, why: &str| {
        let said = not_a_releases(NAMES_ONE, is).unwrap_or_default();
        assert!(said.contains(why), "{said:?} for {is}");
    };
    refused(&NAMES_ONE.replace("- Waiting.", "- Waiting.\n- Mine."), "no release's section is new");
    refused(&released.replace("- Waiting.", "- Waiting.\n- Mine."), "\"- Mine.\" is new under");
    // Where git puts the line of a branch from before the release, without a conflict (#354).
    refused(&NAMES_ONE.replace("- Goes (#1).", "- Goes (#1).\n- Mine."), "`## 0.2.0 (2026-12-24)` is not as");
    refused(&released.replace("- First.", "- 1st."), "`## 0.1.0 (2026-12-20)` is not as");
    refused(
        &released.replace("## 0.1.0 (2026-12-20)\n\n- First.\n", ""),
        "`## 0.1.0 (2026-12-20)` is not as",
    );
}

#[test]
fn a_releases_section_comes_back_to_main_by_a_pull_request() {
    let repo = Repo::new("back");
    repo.write("CHANGELOG.md", NAMES_ONE);
    repo.commit("0.2.0's section");
    repo.git(&["checkout", "-q", "-b", "release"]);
    repo.write(
        "CHANGELOG.md",
        &NAMES_ONE.replace("## 0.2.0 (", "## 0.3.0 (2026-12-25)\n\n- More.\n\n## 0.2.0 ("),
    );
    repo.commit("0.3.0's section");
    assert_eq!(since_main(&repo), Ok(()));
    assert_eq!(merged(&repo, "release"), Ok(()));
}
