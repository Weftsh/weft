use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;

const SHOP: &str = r#"@shop
Feature: A shop
  What it is for.

  Background:
    Given a shop

  # Why the first is there.
  @first
  Scenario: One
    When I open it
      | day | hour |
      | Mon | 9    |
    Then it says
      """
      Welcome
      Scenario: not one
      """

  # Scenario: nor is this
  Scenario: Two
    Then it closes

  Scenario Outline: Sold <what> for <price>
    When I buy <what>

    Examples:
      | what | price |
      | tea  | 3     |

      # Dearer.
      | cake | 5     |

  Rule: At night

    Background:
      Given the lamp is on

    Scenario: Three
      Then it is lit

  @late
  Rule: On Sundays
    Scenario: Four
      Then it is shut
"#;

/// The names of the scenarios that `SHOP` with `old` replaced by `new` adds or edits.
fn after(old: &str, new: &str) -> Vec<String> {
    assert_eq!(SHOP.matches(old).count(), 1, "{old:?} stands in it once");
    touched(SHOP, &SHOP.replace(old, new)).into_iter().map(|scenario| scenario.name).collect()
}

const ALL: [&str; 6] = ["One", "Two", "Sold tea for 3", "Sold cake for 5", "Three", "Four"];

#[test]
fn reads_each_scenario_and_each_row_at_its_own_line_and_nothing_that_only_looks_like_one() {
    let read: Vec<(usize, String)> = read(SHOP).into_iter().map(|s| (s.line, s.name)).collect();
    let lines = [10, 21, 29, 32, 39, 44];
    let expected: Vec<(usize, String)> = lines.into_iter().zip(ALL.map(str::to_owned)).collect();
    assert_eq!(read, expected);
}

#[test]
fn a_scenario_has_the_tags_of_all_it_stands_in() {
    let tags: Vec<Vec<String>> = read(SHOP).into_iter().map(|scenario| scenario.tags).collect();
    assert_eq!(tags.first().unwrap(), &["shop", "first"]);
    assert_eq!(tags.last().unwrap(), &["shop", "late"]);
}

#[test]
fn names_a_new_scenario_and_not_the_one_before_it() {
    let new = "\n  Scenario: Five\n    Then it opens\n";
    let more = format!("{SHOP}{new}");
    assert_eq!(touched(SHOP, &more).into_iter().map(|s| s.name).collect::<Vec<_>>(), ["Five"]);
    // In the middle, and one taken out: its neighbours are as they were.
    let two = "  # Scenario: nor is this\n";
    assert_eq!(after(two, &format!("  Scenario: Five\n    Then it opens\n\n{two}")), ["Five"]);
    assert!(after("  # Scenario: nor is this\n  Scenario: Two\n    Then it closes\n\n", "").is_empty());
}

#[test]
fn names_a_scenario_with_a_line_changed_added_or_removed_and_none_beside_it() {
    for (old, new) in [
        ("When I open it", "When I open the door"),
        ("    When I open it\n", "    When I open it\n    And I wait\n"),
        ("  @first\n", "  @second\n"),
        ("  @first\n", ""),
        ("# Why the first is there.", "# Why it is there."),
        ("| Mon | 9    |", "| Mon | 10   |"),
        ("Welcome", "Come in"),
        ("      Scenario: not one\n", ""),
    ] {
        assert_eq!(after(old, new), ["One"], "{old:?} to {new:?}");
    }
    // The last line of a scenario, with the next one's right below it.
    assert_eq!(after("    When I open it\n      | day | hour |\n      | Mon | 9    |\n", ""), ["One"]);
    assert_eq!(after("  Scenario: Two\n    Then it closes\n", "  Scenario: Two\n"), ["Two"]);
}

#[test]
fn names_all_that_stands_under_a_changed_background_or_tag() {
    assert_eq!(after("Given a shop", "Given a big shop"), ALL);
    assert_eq!(after("@shop\n", "@store\n"), ALL);
    assert_eq!(after("Given the lamp is on", "Given the lamp is off"), ["Three"]);
    assert_eq!(after("@late", "@early"), ["Four"]);
    assert!(after("What it is for.", "What it does.").is_empty());
}

#[test]
fn names_the_row_that_changed_and_every_row_when_anything_else_of_the_outline_did() {
    assert_eq!(after("| cake | 5     |", "| cake | 6     |"), ["Sold cake for 6"]);
    assert_eq!(
        after("      | tea  | 3     |\n", "      | tea  | 3     |\n      | jam  | 4     |\n"),
        ["Sold jam for 4"]
    );
    assert!(after("      | tea  | 3     |\n", "").is_empty());
    assert_eq!(after("When I buy <what>", "When I take <what>"), ["Sold tea for 3", "Sold cake for 5"]);
    assert_eq!(after("    Examples:", "    @cheap\n    Examples:"), ["Sold tea for 3", "Sold cake for 5"]);
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn feature(name: &str) -> String {
    std::fs::read_to_string(repo_root().join(FEATURES).join(name)).unwrap()
}

#[test]
fn a_row_of_a_real_outline_has_the_line_of_the_row() {
    let text = feature("platform-json.feature");
    let lines: Vec<&str> = text.lines().collect();
    let rows: Vec<&str> = read(&text)
        .iter()
        .filter(|scenario| scenario.name.starts_with("Anything platform.json does not know"))
        .map(|scenario| lines[scenario.line - 1].trim())
        .collect();
    assert!(rows.len() > 5, "{rows:?}");
    assert!(rows[0].starts_with(r#"| { "redirects": "#), "{rows:?}");
    assert!(rows.iter().all(|row| row.starts_with('|') && !row.contains("| said ")), "{rows:?}");
}

/// Counted another way than `read` does: each `Scenario:`, and each line of a table under `Examples:` but its first.
#[test]
fn finds_every_scenario_there_is_in_specs_features() {
    let files = crate::scan::repo_files(&repo_root()).unwrap();
    let files: Vec<&String> = files.iter().filter(|file| is_feature(file)).collect();
    assert!(files.len() > 100, "{}", files.len());
    for file in files {
        let text = std::fs::read_to_string(repo_root().join(file)).unwrap();
        let (mut found, mut tables, mut in_table) = (0, 0, false);
        // Every second piece between `"""` is a text that a step has.
        for line in text.split("\"\"\"").step_by(2).flat_map(str::lines).map(str::trim) {
            if line == "Examples:" {
                (tables, in_table) = (tables + 1, true);
            } else if line.starts_with("Scenario") {
                in_table = false;
                found += usize::from(line.starts_with("Scenario:"));
            } else if in_table && line.starts_with('|') {
                found += 1;
            }
        }
        assert_eq!(read(&text).len(), found - tables, "{file}");
    }
}

#[test]
fn says_what_runs_a_scenario_that_neither_runner_does() {
    let scripts = scripts(&repo_root()).unwrap();
    assert_eq!(scripts.len(), 8, "{scripts:?}");
    let who = |file: &str| {
        let scenario = read(&feature(file)).remove(0);
        elsewhere(&format!("{FEATURES}{file}"), &scenario.tags, &scripts)
    };
    assert_eq!(who("targets.feature").unwrap(), "tools/load-test.sh carries it out");
    assert!(who("site/docs.feature").unwrap().contains("web/site"));
    assert_eq!(who("replicas.feature"), None);
    assert_eq!(who("dashboard/projects-draw.feature"), None);
    let pending = elsewhere("specs/features/later.feature", &["pending".to_owned()], &scripts);
    assert!(pending.unwrap().contains("@pending"));
}

/// A repository made up for one test, gone with it.
struct Repo(PathBuf);

impl Drop for Repo {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

impl Repo {
    fn new(name: &str) -> Self {
        let repo = Self(std::env::temp_dir().join(format!("xtask-scenarios-{}-{name}", std::process::id())));
        drop(std::fs::remove_dir_all(&repo.0));
        std::fs::create_dir_all(&repo.0).unwrap();
        repo.git(&["init", "-q", "-b", "main"]);
        repo.write("crates/features/src/scripted.rs", r#"    ("load", "tools/load-test.sh"),"#);
        repo.write("specs/features/shop.feature", SHOP);
        repo.commit();
        repo
    }

    fn git(&self, args: &[&str]) {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let done = Command::new("git").args(who).args(args).current_dir(&self.0).output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "a change"]);
    }
}

#[test]
fn names_what_is_committed_and_what_is_not_by_file_and_line_and_apart_what_others_run() {
    let repo = Repo::new("named");
    repo.git(&["checkout", "-q", "-b", "change"]);
    repo.write(
        "specs/features/shop.feature",
        &SHOP.replace("it closes", "it shuts").replace("it is shut", "no"),
    );
    repo.commit();
    repo.write("specs/features/b.feature", "@load\nFeature: B\n  Scenario: Heavy\n    Then it holds\n");
    repo.write("specs/features/a.feature", "Feature: A\n  Scenario: New\n    Then it is there\n");
    repo.write("docs/a.md", "Scenario: none\n");
    // What `main` got since the change began is not the change's.
    repo.git(&["stash", "-q", "-u"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.write("specs/features/shop.feature", &SHOP.replace("I open it", "I knock"));
    repo.commit();
    repo.git(&["checkout", "-q", "change"]);
    repo.git(&["stash", "pop", "-q"]);

    let since = since(&repo.0, "main").unwrap();
    let expected = [
        "specs/features/a.feature:2 New",
        "specs/features/shop.feature:21 Two",
        "specs/features/shop.feature:44 Four",
    ];
    assert_eq!(since.run, expected);
    assert_eq!(since.elsewhere, ["specs/features/b.feature:3 Heavy: tools/load-test.sh carries it out"]);
}

#[test]
fn a_change_with_no_scenario_names_none_and_a_commit_that_is_not_there_is_refused() {
    let repo = Repo::new("none");
    std::fs::remove_file(repo.0.join("specs/features/shop.feature")).unwrap();
    assert_eq!(since(&repo.0, "main").unwrap(), Since::default());
    let refused = since(&repo.0, "origin/gone").unwrap_err().to_string();
    assert!(refused.contains("origin/gone") && refused.contains("git fetch"), "{refused}");
}
