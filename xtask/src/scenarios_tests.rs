use std::path::{Path, PathBuf};

use super::*;
use crate::test_programs::program;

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

/// The line of each scenario and of each row, as the parser finds them that `weft-features` runs these files with.
/// It has a table's place and not its rows', which a comment or an empty line between them moves: those are counted in
/// the table's own text.
fn as_the_runner_reads(text: &str) -> Vec<usize> {
    let feature = gherkin::Feature::parse(text, gherkin::GherkinEnv::default()).unwrap();
    let line_at = |offset: usize| text[..offset].matches('\n').count() + 1;
    let mut found = Vec::new();
    for scenario in feature.scenarios.iter().chain(feature.rules.iter().flat_map(|rule| &rule.scenarios)) {
        if scenario.examples.is_empty() {
            found.push(line_at(scenario.span.start));
        }
        for table in scenario.examples.iter().filter_map(|examples| examples.table.as_ref()) {
            let end = table.span.end.min(text.len());
            let lines = (line_at(table.span.start)..).zip(text[table.span.start..end].lines());
            let rows: Vec<usize> =
                lines.filter(|(_, row)| row.trim().starts_with('|')).map(|(line, _)| line).collect();
            assert_eq!(rows.len(), table.rows.len(), "{table:?}");
            found.extend(&rows[1..]);
        }
    }
    found
}

fn lines_read(text: &str) -> Vec<usize> {
    read(text).iter().map(|scenario| scenario.line).collect()
}

/// What no file of `specs/features` may have today, and any may tomorrow.
#[test]
fn finds_the_scenarios_the_runner_finds_however_they_are_written() {
    let text = r"Feature: Many ways
  Example: One
    Given a shop

  Scenario Template: Sold <what>
    When I buy <what>

    @small
    Examples: the small ones
      | what |
      # Hot.
      | tea  |

      | milk |

    Scenarios:
      | what |
      | cake |

  Rule: At night
    Background:
      Given these lamps
        | lamp | on  |
        | hall | yes |

    Scenario: Two
      Then it is lit
";
    assert_eq!(as_the_runner_reads(text), [2, 12, 14, 18, 26]);
    assert_eq!(lines_read(text), [2, 12, 14, 18, 26]);
    assert_eq!(lines_read(SHOP), as_the_runner_reads(SHOP));
}

/// Held to the runner's own parser, never to what a file says: a change to one of them does not run this test.
#[test]
fn finds_every_scenario_there_is_in_specs_features() {
    let files = crate::scan::repo_files(&repo_root()).unwrap();
    let files: Vec<&String> = files.iter().filter(|file| is_feature(file)).collect();
    assert!(!files.is_empty());
    for file in files {
        let text = std::fs::read_to_string(repo_root().join(file)).unwrap();
        assert_eq!(lines_read(&text), as_the_runner_reads(&text), "{file}");
    }
}

/// The list as `weft-features` has it now, whose file runs this test when it changes (`READ_BY_TESTS`).
#[test]
fn reads_each_tag_a_script_carries_out_or_says_that_it_cannot() {
    scripts(&repo_root()).unwrap();

    let list = |count: usize, entries: &str| {
        listed_scripts(&format!("/// Each tag.\nconst S: [(&str, &str); {count}] = [\n{entries}\n];\n"))
    };
    let load = ("load".to_owned(), "tools/load-test.sh".to_owned());
    let cost = ("cost".to_owned(), "tools/cost-test.sh".to_owned());
    // The second as rustfmt writes one too long for a line.
    let both = "    (\"load\", \"tools/load-test.sh\"),\n    (\n        \"cost\",\n        \"tools/cost-test.sh\",\n    ),";
    assert_eq!(list(2, both), Some(vec![load, cost]));
    // One it cannot read, or a list in another form: refused, and not left out.
    assert_eq!(list(3, both), None);
    assert_eq!(list(1, "    (\"load\", LOAD_TEST),"), None);
    assert_eq!(listed_scripts("static S: &[(&str, &str)] = &[(\"load\", \"tools/load-test.sh\")];"), None);
}

#[test]
fn says_what_runs_a_scenario_that_neither_runner_does() {
    let scripts = [("load".to_owned(), "tools/load-test.sh".to_owned())];
    let who = |file: &str, tags: &[&str]| {
        let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
        elsewhere(&format!("{FEATURES}{file}"), &tags, &scripts)
    };
    assert_eq!(who("heavy.feature", &["slow", "load"]).unwrap(), "tools/load-test.sh carries it out");
    assert!(who("site/pages.feature", &["browser"]).unwrap().contains("web/site"));
    assert!(who("later.feature", &["pending"]).unwrap().contains("@pending"));
    assert_eq!(who("shop.feature", &[]), None);
    assert_eq!(who("dashboard/shop.feature", &["browser"]), None);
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
        repo.write(SCRIPTED, "const S: [(&str, &str); 1] = [(\"load\", \"tools/load-test.sh\")];\n");
        repo.write("specs/features/shop.feature", SHOP);
        repo.commit();
        repo
    }

    fn git(&self, args: &[&str]) {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let done = program("git").args(who).args(args).current_dir(&self.0).output().unwrap();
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
fn tells_the_scenarios_of_weft_features_from_those_a_browser_runs() {
    let repo = Repo::new("browser");
    let feature = |tag: &str| format!("{tag}\nFeature: A\n  Scenario: New\n    Then it is there\n");
    std::fs::create_dir_all(repo.0.join("specs/features/dashboard")).unwrap();
    repo.write("specs/features/dashboard/a.feature", &feature("@browser"));
    repo.write("specs/features/b.feature", &feature(""));
    repo.write("specs/features/c.feature", &feature("@load"));
    let here = ("specs/features/b.feature:3".to_owned(), "New".to_owned());
    let browser = ("specs/features/dashboard/a.feature:3".to_owned(), "New".to_owned());
    assert_eq!(to_run(&repo.0, "main").unwrap(), (vec![here.clone()], vec![browser.clone()]));
    assert_eq!(at(&repo.0, "b.feature:3", false).unwrap(), here);
    for place in ["a.feature:3", "specs/features/dashboard/a.feature:3"] {
        assert_eq!(at(&repo.0, place, true).unwrap(), browser);
    }
    for (place, how) in [("dashboard/a.feature:3", "Playwright"), ("c.feature:3", "tools/load-test.sh")] {
        let refused = at(&repo.0, place, false).unwrap_err().to_string();
        assert!(refused.contains("is not run by weft-features") && refused.contains(how), "{refused}");
    }
}

#[test]
fn names_after_them_some_that_use_a_step_whose_code_changed_and_says_what_is_left_out() {
    let repo = Repo::new("steps");
    let steps = "crates/features/src/steps/shop.rs";
    let step = |words: &str, does: &str| format!("#[given(\"{words}\")]\nfn a() {{\n    {does}();\n}}\n");
    let text = |lamp: &str| {
        let unused = step("a cellar", lamp);
        format!("{}{}{unused}", step("a shop", "open"), step("the lamp is on", lamp))
    };
    repo.write(steps, &text("light"));
    let many: String = (1..=14).map(|n| format!("  Scenario: N{n}\n    Given a shop\n")).collect();
    repo.write("specs/features/many.feature", &format!("Feature: Many\n{many}"));
    repo.commit();
    repo.git(&["checkout", "-q", "-b", "change"]);
    // Its own line changed, and it stands in a `Background`.
    repo.write(steps, &text("lit"));
    let three = "specs/features/shop.feature:39 Three";
    assert_eq!(since(&repo.0, "main").unwrap().run, [three], "no feature file changed");
    let (shaken, _) = to_run(&repo.0, "main").unwrap();
    assert_eq!(shaken, [("specs/features/shop.feature:39".to_owned(), "Three".to_owned())]);
    repo.write("specs/features/new.feature", "Feature: New\n  Scenario: New\n    Given a shop\n");
    repo.write("crates/features/src/world.rs", "struct World;\n");
    let found = since(&repo.0, "main").unwrap();
    assert_eq!(found.run, ["specs/features/new.feature:2 New", three]);
    let unused = format!("no scenario that weft-features run uses `a cellar` ({steps}:9)");
    let beside =
        "nothing is run for crates/features/src/world.rs: it holds no step, and steps may use it".to_owned();
    assert_eq!(found.unrun, [beside.clone(), unused.clone()]);

    // Every step of the file for its helper, after that one: twelve of the 21 that use the first.
    repo.write(steps, &format!("fn lit() {{}}\n{}", text("lit")));
    let found = since(&repo.0, "main").unwrap();
    assert_eq!(found.run.len(), 1 + 12);
    assert_eq!(found.run.get(1).unwrap(), three);
    assert_eq!(found.run.last().unwrap(), "specs/features/many.feature:22 N11");
    let left = format!("left out: 8 of the 21 scenarios that use `a shop` ({steps}:2)");
    assert_eq!(found.unrun, [beside, unused.replace(":9)", ":10)"), left]);
}

#[test]
fn a_change_with_no_scenario_names_none_and_a_commit_that_is_not_there_is_refused() {
    let repo = Repo::new("none");
    std::fs::remove_file(repo.0.join("specs/features/shop.feature")).unwrap();
    assert_eq!(since(&repo.0, "main").unwrap(), Since::default());
    let refused = since(&repo.0, "origin/gone").unwrap_err().to_string();
    assert!(refused.contains("origin/gone") && refused.contains("git fetch"), "{refused}");
}

#[test]
fn a_file_that_cannot_be_read_is_named() {
    let repo = Repo::new("unread");
    std::fs::write(repo.0.join("specs/features/odd.feature"), b"Feature: \xff\n").unwrap();
    let refused = since(&repo.0, "main").unwrap_err().to_string();
    assert!(refused.contains("specs/features/odd.feature"), "{refused}");
}
