use serde_json::json;

use super::super::Wanted;
use super::super::tests::{planned_for, refused};
use super::*;

const WAITS: &str = "specs/features/dashboard/deployments.feature:49";
const OPENS: &str = "specs/features/dashboard/pages.feature:11";

/// What is said of the answer `again.mjs` writes for two scenarios, `(runs, failed)` each.
fn judged(ran: [(u32, u32); 2], stopped: Option<&str>, trouble: Option<&str>) -> (String, bool) {
    let one = |(file, line, name), (runs, failed): (u32, u32)| {
        let first = (failed > 0).then_some("Then it waits\nstill there");
        let file = format!("specs/features/dashboard/{file}");
        json!({"file": file, "line": line, "name": name, "runs": runs, "failed": failed, "first": first})
    };
    // A row of `Examples` has its own name there.
    let scenarios = [
        one(("deployments.feature", 49, "It waits"), ran[0]),
        one(("pages.feature", 11, "It opens | 1280 |"), ran[1]),
    ];
    let answer = json!({"passed": false, "stopped": stopped, "trouble": trouble, "scenarios": scenarios});
    let listed = [(WAITS, "It waits"), (OPENS, "It opens")];
    let listed = listed.map(|(place, name)| (place.to_owned(), name.to_owned())).into();
    judge(&answer, Duration::from_millis(180_250), &listed)
}

#[test]
fn names_each_scenario_that_failed_how_often_why_and_how_to_run_it_again() {
    let (said, passed) = judged([(10, 3), (10, 0)], None, None);
    assert!(!passed);
    let begins = format!(
        "2 scenarios ran, 10 times each\n\n{WAITS} It waits failed in 3 of its 10 runs. The first time it said:\n\
         Then it waits\nstill there\n\nWait for what the page itself says"
    );
    assert!(said.starts_with(&begins), "{said}");
    let ends = format!("To run one again:\n  cargo xtask shake --dashboard --scenario {WAITS}");
    assert!(said.ends_with(&ends), "{said}");
    assert_eq!(
        judged([(10, 0), (10, 0)], None, None),
        ("2 scenarios ran, 10 times each\nnone failed".to_owned(), true)
    );
}

#[test]
fn says_when_the_time_was_over_after_fewer_than_five_runs_and_passes_what_came_to_its_end() {
    let over = Some("the 180 seconds were over");
    let (said, passed) = judged([(4, 0), (3, 0)], over, None);
    assert!(passed, "{said}");
    let begins = "2 scenarios ran, 3 to 4 times each; stopped at 180.3 seconds\nfewer than 5 runs say little: run the \
                  ones that matter alone, with --dashboard --scenario\n";
    assert!(said.starts_with(begins), "{said}");
    let (said, passed) = judged([(1, 0), (0, 0)], over, None);
    assert!(passed && said.contains(&format!("\nnever got to its end: {OPENS} It opens")), "{said}");
    let (said, passed) = judged([(0, 0), (0, 0)], over, None);
    assert!(!passed && said.contains("none of them was tried"), "{said}");
}

#[test]
fn never_passes_a_run_that_ended_without_its_result() {
    let taken = "Error: a port is taken";
    let (said, passed) = judged([(1, 0), (1, 0)], None, Some(taken));
    assert!(!passed && said.starts_with("Error: a port is taken\nagain.mjs ended with no answer"), "{said}");
    let (said, passed) = judged([(2, 1), (2, 0)], None, Some(taken));
    assert!(!passed && said.contains("failed in 1 of its 2 runs") && said.ends_with(taken), "{said}");
    let (said, passed) = judged([(9, 0), (10, 0)], None, None);
    assert!(!passed, "{said}");
}

#[test]
fn ci_shakes_a_pull_request_for_a_dashboard_scenario_and_for_no_other() {
    let scenario = |tag: &str| format!("{tag}\nFeature: A\n  Scenario: One\n    Then it is there\n");
    let only = Wanted { dashboard: true, ..Wanted::default() };
    let file = "specs/features/dashboard/a.feature";
    assert_eq!(planned_for("browser", file, &scenario("@browser")), only);
    assert_eq!(planned_for("browser-pending", file, &scenario("@browser @pending")), Wanted::default());
    let site = "specs/features/site/a.feature";
    assert_eq!(planned_for("browser-site", site, &scenario("@browser")), Wanted::default());
    let here = planned_for("browser-none", "specs/features/a.feature", &scenario(""));
    assert_eq!(here, Wanted { here: true, ..Wanted::default() });
    assert_eq!(planned_for("browser-page", "web/dashboard/src/a.ts", "export {};"), Wanted::default());
}

#[test]
fn ci_shakes_a_pull_request_that_changes_only_a_step_of_a_dashboard_scenario() {
    let step = "Given(\"a page\", async () => {});\n";
    let planned = planned_for("browser-step", "web/dashboard/tests/steps/page.ts", step);
    assert_eq!(planned, Wanted { dashboard: true, ..Wanted::default() });
}

#[test]
fn refuses_what_it_does_not_run_and_says_who_does() {
    for args in
        [&["--dashboard", "--test", "a"][..], &["--dashboard", "--scenario"], &["--scenario", "--dashboard"]]
    {
        assert_eq!(refused(args), USAGE);
    }
    let first = |file: &str| {
        let text = std::fs::read_to_string(crate::own_tree::file(&format!("specs/features/{file}"))).unwrap();
        1 + text.lines().position(|line| line.trim().starts_with("Scenario:")).unwrap()
    };
    let here = format!("specs/features/replicas.feature:{}", first("replicas.feature"));
    let said = refused(&["--dashboard", "--scenario", &here]);
    assert!(said.ends_with("weft-features runs it, without `--dashboard`"), "{said}");
    let place = format!("deployments.feature:{}", first("dashboard/deployments.feature"));
    let said = refused(&["--scenario", &format!("specs/features/dashboard/{place}")]);
    assert!(said.ends_with("Playwright runs it, in a browser, with `--dashboard`"), "{said}");
    // It reads the feature file it is told of, which `first` asked for by name.
    let found = in_scenarios::named(crate::own_tree::whole(), &["--scenario", &place], true).unwrap();
    assert_eq!(found[0].0, format!("specs/features/dashboard/{place}"));
}
