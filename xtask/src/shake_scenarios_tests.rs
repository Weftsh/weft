use std::time::Duration;

use super::super::results::Ended;
use super::*;
use crate::own_tree::{file, whole};

const SHUT: &str = "specs/features/shop.feature:21";
const OPEN: &str = "specs/features/shop.feature:44";

/// Runs of the scenarios as nextest 0.9.154 wrote them down, each with what it printed: nothing is a run that passed.
fn ended(runs: &[&str], stopped: Option<Duration>, log: &str) -> Ended {
    let line = |(run, said): (usize, &&str)| {
        let event = if said.is_empty() { "ok" } else { "failed" };
        let name = format!("{PACKAGE}@stress-{run}$run::{SCENARIOS}");
        serde_json::json!({"type": "test", "event": event, "name": name, "stdout": said}).to_string() + "\n"
    };
    let json = runs.iter().enumerate().map(line).collect();
    let success = stopped.is_none() && runs.iter().all(|said| said.is_empty());
    Ended { of: Of::Scenarios, json, log: log.to_owned(), stopped, success }
}

fn judged(ended: &Ended) -> (String, bool) {
    let listed = [(SHUT, "It shuts"), (OPEN, "It opens")];
    ended.judge(&listed.map(|(place, name)| (place.to_owned(), name.to_owned())).into())
}

#[test]
fn names_each_scenario_that_failed_how_often_why_and_how_to_run_it_again() {
    let failed = |why: &str| format!("steps\n{FAILED}{SHUT} It shuts | Then it shuts | {why}\npanicked");
    let (first, later) = (failed("still open"), failed("later words"));
    let mut runs = [""; 10];
    (runs[1], runs[4]) = (&first, &later);
    let (said, passed) = judged(&ended(&runs, None, ""));
    assert!(!passed);
    let expected = format!(
        "2 scenarios ran, 10 times each\n\n{SHUT} It shuts failed in 2 of its 10 runs. The first time it said:\n\
         Then it shuts | still open\n\n"
    );
    assert!(said.starts_with(&expected), "{said}");
    assert!(said.ends_with(&format!("To run one again:\n  cargo xtask shake --scenario {SHUT}")), "{said}");
}

#[test]
fn names_a_run_that_failed_at_its_end_with_all_its_scenarios_passed() {
    let mut runs = [""; 10];
    runs[2] = "the scenarios held 3000 MB at their end";
    let (said, passed) = judged(&ended(&runs, None, ""));
    assert!(!passed);
    let expected = "\n\nno scenario failed, but at its end the run itself failed in 1 of its 10 runs. The first time \
                    it said:\nthe scenarios held 3000 MB at their end\n";
    assert!(said.contains(expected), "{said}");
    assert!(said.ends_with(&format!("cargo xtask shake --scenario {SHUT} --scenario {OPEN}")), "{said}");
}

#[test]
fn a_run_stopped_at_the_limit_has_not_failed_and_one_that_ends_with_no_result_has() {
    let log = format!(
        "  Cancelling due to signal: 1 test still running\n     SIGTERM [   2.662s] [ 2/10] (1/1) {PACKAGE} \
         run::{SCENARIOS}\n"
    );
    let limit = Some(Duration::from_millis(22_500));
    let (said, passed) = judged(&ended(&["", "cut off"], limit, &log));
    assert!(passed, "{said}");
    assert!(
        said.starts_with("2 scenarios ran, 1 times each; stopped at 22.5 seconds\nfewer than 5 runs"),
        "{said}"
    );
    assert!(said.contains("alone, with --scenario\nnone failed"), "{said}");
    let (said, passed) = judged(&ended(&[], None, "error: no such program"));
    assert!(!passed && said.starts_with("error: no such program\nnextest ended with no answer"), "{said}");
}

#[test]
fn a_stop_before_any_run_came_to_its_end_is_no_pass() {
    let log = format!(
        "  Cancelling due to signal: 1 test still running\n     SIGTERM [  45.012s] [ 1/10] (1/1) {PACKAGE} \
         run::{SCENARIOS}\n"
    );
    for runs in [&[][..], &["cut off"]] {
        let (said, passed) = judged(&ended(runs, Some(Duration::from_secs(180)), &log));
        assert!(!passed && !said.contains("none failed"), "{said}");
        assert!(said.starts_with("0 scenarios ran, 0 times each; stopped at 180 seconds"), "{said}");
        assert!(said.contains("no run came to its end, so none of them was tried"), "{said}");
    }
}

/// `named` reads the feature file it is told of, here the one this asks for by name.
#[test]
fn takes_scenarios_by_their_place_and_refuses_one_that_is_not_there_or_that_others_run() {
    let feature = std::fs::read_to_string(file("specs/features/replicas.feature")).unwrap();
    let line = 1 + feature.lines().position(|line| line.trim().starts_with("Scenario:")).unwrap();
    let place = format!("replicas.feature:{line}");
    let in_full = format!("specs/features/{place}");
    let found = named(whole(), &["--scenario", &place, "--scenario", &in_full], false).unwrap();
    assert_eq!(found.iter().map(|(place, _)| place.as_str()).collect::<Vec<_>>(), [&in_full, &in_full]);
    let refused = |place: &str| named(whole(), &["--scenario", place], false).unwrap_err().to_string();
    assert!(refused("replicas.feature:1").contains("no scenario stands there"));
    assert!(refused("gone.feature:1").starts_with("specs/features/gone.feature: "));
    assert!(refused("replicas").contains("is no `<file>:<line>`"));
}

/// Another beginning there, and every failure would read as one of the run itself.
#[test]
fn finds_the_line_as_weft_features_prints_it() {
    let printed = std::fs::read_to_string(file("crates/features/src/failed.rs")).unwrap();
    assert!(printed.contains(&format!("const MARK: &str = {FAILED:?};")));
}
