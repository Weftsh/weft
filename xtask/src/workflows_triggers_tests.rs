use super::{events, problems};

/// What started factory-restarts.yml while GitHub did not run it for four hours, and nobody else could (#671).
const RESTARTS: &str = r#"name: Factory restarts

on:
  schedule:
    # Not at the full hour, when GitHub starts everybody's.
    - cron: "4-59/10 * * * *"

permissions: {}
"#;

fn workflow(file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows");
    std::fs::read_to_string(root.join(file)).expect(file)
}

#[test]
fn refuses_a_schedule_that_nothing_else_can_stand_in_for() {
    let found = problems(RESTARTS);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 4);
    assert!(found[0].1.contains("no `workflow_dispatch`"), "{found:?}");
}

#[test]
fn passes_a_schedule_that_can_be_started_by_hand_and_a_workflow_without_one() {
    let by_hand = RESTARTS.replace("\npermissions", "  workflow_dispatch:\n\npermissions");
    assert_eq!(problems(&by_hand), Vec::new());
    assert_eq!(problems("on:\n  push:\n    branches: [main]\n"), Vec::new());
}

/// The file is named where a person reads it: in what `cargo xtask check` prints.
#[test]
fn the_check_names_the_file() {
    let root = std::env::temp_dir().join(format!("xtask-triggers-{}", std::process::id()));
    let dir = root.join(crate::workflows::DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("factory-restarts.yml"), RESTARTS).unwrap();
    let found = crate::workflows::shape(&root);
    std::fs::remove_dir_all(&root).unwrap();
    let named = ".github/workflows/factory-restarts.yml:4: has a `schedule`";
    assert!(found.iter().any(|problem| problem.starts_with(named)), "{found:?}");
}

#[test]
fn reads_every_way_to_say_what_starts_a_workflow() {
    for (on, named) in [
        ("on: schedule\n", &["schedule"][..]),
        ("on: [push, schedule] # not workflow_dispatch\n", &["push", "schedule"]),
        ("on:\n  - push\n  - schedule\n", &["push", "schedule"]),
        (
            "'on':\n    schedule: # at night\n      - cron: \"1 2 * * *\"\n    workflow_dispatch:\n",
            &["schedule", "workflow_dispatch"],
        ),
        // What an event is told is not an event, and neither is a word further down.
        (
            "on:\n  workflow_run:\n    workflows: [schedule]\n  # schedule:\nenv:\n  schedule: 1\n",
            &["workflow_run"],
        ),
    ] {
        let found: Vec<String> = events(on).into_iter().map(|(_, event)| event).collect();
        assert_eq!(found, named, "{on}");
    }
}

/// The restarts start with whatever CI run ends, of any branch, and take nothing from it: `main`'s script, one at a time
/// (specs/tla/FactoryRestarts.tla takes that as given).
#[test]
fn a_finished_ci_run_starts_the_restarts_and_tells_them_nothing() {
    let text = workflow("factory-restarts.yml");
    let named: Vec<String> = events(&text).into_iter().map(|(_, event)| event).collect();
    assert_eq!(named, ["workflow_run", "workflow_dispatch", "schedule"]);

    let plain = crate::scan::strip_hash_comments(&text);
    assert!(
        plain
            .contains("  workflow_run:\n    workflows: [CI]\n    types: [completed]\n  workflow_dispatch:\n"),
        "{plain}"
    );
    assert!(workflow("ci.yml").contains("\nname: CI\n") || workflow("ci.yml").starts_with("name: CI\n"));
    assert!(!plain.contains("github.event"), "it takes something from what started it: {plain}");
    assert!(
        plain.contains("\nconcurrency:\n  group: factory-restarts\n\n"),
        "one at a time, none cut off: {plain}"
    );
    assert_eq!(plain.matches("actions/checkout@").count(), 1);
    assert_eq!(plain.matches("          ref: main\n").count(), 1);
}
