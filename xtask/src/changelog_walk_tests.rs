use super::super::gate::{Change, hold};
use super::super::repo::Repo;
use super::has_step;

/// An area's file as the real ones are: a step, one whose name is made up as it runs, and one through a helper.
const SHOP: &str = r#"await step("a page is served", async () => {});
await step(`it answers in ${list.join(", ")} too`, async () => {});
await reads("a rollback is \"served\" at once", "a rollback", (part) => {});
note("no step", "a word in passing");
"#;

/// `main` with the area `shop`, and the branch `mine` that promises something, with a commit for each of `messages`.
fn change(name: &str, messages: &[&str]) -> Repo {
    let repo = Repo::new(&format!("walk-{name}"));
    repo.write("tools/walk/areas/shop.mjs", SHOP);
    repo.commit("The walk");
    repo.branch("mine", "main", messages);
    repo
}

/// What the gate says of the branch `mine`, which is the same here and on the checkout GitHub makes of it.
fn asked(repo: &Repo) -> Result<(), String> {
    repo.git(&["checkout", "-q", "mine"]);
    let here = hold(&repo.dir, Change::Since("main")).map_err(|why| why.to_string());
    repo.git(&["checkout", "-q", "--detach", "main"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "mine"]);
    let there = hold(&repo.dir, Change::Merged).map_err(|why| why.to_string());
    assert_eq!(here, there);
    here
}

fn refused(name: &str, messages: &[&str], why: &[&str]) {
    let said = asked(&change(name, messages)).unwrap_err();
    for why in why {
        assert!(said.contains(why), "{name}: {said}");
    }
    assert!(said.contains("\n  Walk: <area>: <step> "), "{name}: {said}");
    assert!(said.contains("\n  Not walked: <why a machine cannot>\n"), "{name}: {said}");
    assert!(said.contains("git commit --allow-empty -m 'Walk: "), "{name}: {said}");
}

#[test]
fn a_note_comes_with_a_step_or_a_reason_in_any_commit() {
    let passes = [
        ("step", vec!["Changelog: A.\nWalk: shop: a page is served"]),
        ("made-up-name", vec!["Changelog: A.", "Walk: shop: it answers in ${list.join(\", \")} too\r"]),
        ("helper", vec!["Changelog: A.", "More", "Walk: shop: a rollback is \\\"served\\\" at once"]),
        ("reason", vec!["Not walked: only a real card is charged", "Changelog: A.\nChangelog: B."]),
        ("no-note", vec!["Changelog: A.", "Changelog: replaces\nChangelog: B.\nNot walked: a word"]),
    ];
    for (name, messages) in passes {
        assert_eq!(asked(&change(name, &messages)), Ok(()), "{name}");
    }
}

#[test]
fn a_note_with_neither_is_refused_by_name() {
    let neither = "says \"A.\", and none of its own commits says which step";
    refused("neither", &["Changelog: A."], &[neither]);
    refused("neither-of-two", &["Changelog: A.\nChangelog: B."], &["says \"A.\" (and 1 more), and none"]);
    refused("empty-reason", &["Changelog: A.\nNot walked:", "Not walked:  "], &[neither]);
    refused(
        "not-at-the-start",
        &["Changelog: A.\n Walk: shop: a page is served", "See Not walked: x"],
        &[neither],
    );
}

#[test]
fn a_line_that_names_no_step_is_refused_until_a_newer_commit_is_right() {
    let unknown = "`Walk: shop: a page`: tools/walk/areas/shop.mjs has no step `a page`";
    refused("unknown-step", &["Changelog: A.\nWalk: shop: a page"], &[unknown]);
    let area = "`Walk: shoes: a page is served`: there is no area `shoes`";
    refused("unknown-area", &["Changelog: A.\nWalk: shoes: a page is served"], &[area]);
    refused(
        "a-path",
        &["Changelog: A.\nWalk: ../areas/shop: a page is served"],
        &["no area `../areas/shop`"],
    );
    refused("area-alone", &["Changelog: A.\nWalk: shop"], &["names the area `shop` and no step of it"]);
    // Right ones that are older, or beside it, do not say that it was a mistake.
    refused("older", &["Changelog: A.\nWalk: shop: a page is served", "Walk: shop: a page"], &[unknown]);
    refused("beside", &["Changelog: A.\nWalk: shop: a page is served\nWalk: shop: a page"], &[unknown]);
    for (name, right) in [("by-step", "Walk: shop: a page is served"), ("by-reason", "Not walked: a card")] {
        assert_eq!(asked(&change(name, &["Changelog: A.\nWalk: shop: a page", right])), Ok(()), "{name}");
    }
}

#[test]
fn a_step_the_change_adds_counts_and_one_it_takes_away_does_not() {
    let line = "Changelog: A.\nWalk: shop: a cart is kept";
    let repo = change("adds", &[line]);
    assert!(asked(&repo).unwrap_err().contains("has no step `a cart is kept`"));
    repo.git(&["checkout", "-q", "mine"]);
    repo.write(
        "tools/walk/areas/shop.mjs",
        "await step(\n  'x', y);\nawait step('a cart is kept', async () => {});",
    );
    repo.commit("The step");
    assert_eq!(asked(&repo), Ok(()));
    repo.git(&["checkout", "-q", "mine"]);
    repo.commit("Walk: shop: a page is served");
    assert!(asked(&repo).unwrap_err().contains("has no step `a page is served`"));
}

#[test]
fn what_came_in_with_main_is_not_the_changes_own() {
    let repo = change("main", &["A page"]);
    repo.branch("other", "main", &["Changelog: Other.\nWalk: shop: a page is served"]);
    repo.merge("main", 1, "other");
    repo.git(&["checkout", "-q", "mine"]);
    let merge = "Merge main\n\nWalk: shop: a page is served";
    repo.git(&["merge", "-q", "--no-ff", "-m", merge, "main"]);
    repo.commit("Changelog: Mine.");
    assert!(asked(&repo).unwrap_err().contains("says \"Mine.\", and none"));
    // A pull request merged into this one is its own.
    repo.branch("inner", "mine", &["Not walked: a card"]);
    repo.merge("mine", 2, "inner");
    assert_eq!(asked(&repo), Ok(()));
}

#[test]
fn a_change_that_gives_nothing_is_asked_nothing() {
    let repo = Repo::new("walk-nothing");
    repo.git(&["checkout", "-q", "-b", "mine"]);
    repo.write("docs/a.md", "a");
    repo.commit("A page\n\nWalk: shoes: no such");
    assert_eq!(asked(&repo), Ok(()));
}

#[test]
fn a_step_is_the_whole_first_argument() {
    assert!(has_step(SHOP, "a page is served"));
    assert!(has_step("step('one', f)", "one"));
    for no in ["page is served", "a rollback", "a word in passing", "no step\", \"a word in passing"] {
        assert!(!has_step(SHOP, no), "{no}");
    }
    assert!(!has_step(SHOP, "a rollback is \\"), "it goes on after the quote inside it");
}

/// The helper of `promoted.mjs`, and every other way the real files name a step.
#[test]
fn the_steps_of_this_tree_are_found() {
    let promoted = include_str!("../../tools/walk/areas/promoted.mjs");
    assert!(has_step(promoted, "a rollback to a build that is there is served at once"));
}
