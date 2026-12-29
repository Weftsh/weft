use super::{events, problems};

/// Word for word, how a push to `main` ended the clean builds of the one before it, which nobody then measured (#2200).
const ONE_FOR_MAIN: &str = r#"on:
  push:
    branches: [main]
  pull_request:

concurrency:
  group: >-
    build-time-${{ github.ref }}-${{ github.event.pull_request.head.sha }}${{ github.event.label && github.event.label.name != 'build-time-signed-off' &&
    format('-{0}', github.run_id) || '' }}
  cancel-in-progress: true

jobs:
"#;

/// What started build-time.yml, and what it ended, while every label on a pull request cancelled its two builds and
/// began them again (#758).
const BUILD_TIME: &str = r#"name: Build time

on:
  push:
    branches: [main]
  pull_request:
    types: [opened, reopened, synchronize, labeled, unlabeled]
    paths:
      - "Cargo.toml"

permissions:
  contents: read

concurrency:
  group: build-time-${{ github.ref }}
  cancel-in-progress: true

jobs:
"#;

/// What started factory-restarts.yml while GitHub did not run it for four hours, and nobody else could (#671).
const RESTARTS: &str = r#"name: Factory restarts

on:
  schedule:
    # Not at the full hour, when GitHub starts everybody's.
    - cron: "4-59/10 * * * *"

permissions: {}
"#;

/// What is said of a run that any label ends. That the same group is of every commit is workflows_order_tests.rs's.
fn labels(text: &str) -> Vec<(usize, String)> {
    problems(text).into_iter().filter(|(_, said)| said.contains("every label")).collect()
}

fn workflow(file: &str) -> String {
    let own = crate::own_tree::file(&format!(".github/workflows/{file}"));
    std::fs::read_to_string(own).expect(file)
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

#[test]
fn refuses_a_workflow_that_any_label_starts_and_that_ends_the_run_that_is_going() {
    let found = labels(BUILD_TIME);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 14);
    assert!(found[0].1.contains("`github.event.label.name`"), "{found:?}");

    let types = "[opened, reopened, synchronize, labeled, unlabeled]";
    let group = "group: build-time-${{ github.ref }}\n  cancel-in-progress: true";
    let concurrency = format!("concurrency:\n  {group}");
    for (was, is) in [
        (types, "[labeled]"),
        (types, "\n      - opened\n      - 'unlabeled' # taken off"),
        // The label is asked for, but not in the group.
        ("  cancel-in-progress: true", "  # github.event.label.name\n  cancel-in-progress: true"),
        ("in-progress: true", "in-progress: ${{ github.event.label.name != 'x' }}"),
        (group, "cancel-in-progress: true\n  group: x"),
        // It ends the run that waits.
        ("in-progress: true", "in-progress: false"),
        ("  cancel-in-progress: true\n", ""),
        (concurrency.as_str(), "concurrency: { group: x, cancel-in-progress: true }"),
        // A job's own.
        (
            concurrency.as_str(),
            "jobs:\n  a:\n    concurrency:\n      group: x\n      cancel-in-progress: true",
        ),
    ] {
        let text = BUILD_TIME.replace(was, is);
        assert_ne!(text, BUILD_TIME, "{was}");
        assert_eq!(labels(&text).len(), 1, "{text}");
    }
}

#[test]
fn passes_a_workflow_that_keeps_its_labels_apart_or_has_no_group_or_starts_on_none() {
    for (was, is) in [
        ("${{ github.ref }}", "${{ github.ref }}-${{ github.event.label.name }}"),
        (
            "group: build-time-${{ github.ref }}",
            "group: >-\n    build-time-${{ github.ref }}-${{\n    github.event.label.name }}",
        ),
        ("concurrency:\n  group: build-time-${{ github.ref }}\n  cancel-in-progress: true\n", ""),
        (", labeled, unlabeled", ""),
    ] {
        let text = BUILD_TIME.replace(was, is);
        assert_ne!(text, BUILD_TIME, "{was}");
        assert_eq!(labels(&text), Vec::new(), "{text}");
    }
    assert_eq!(problems(&workflow("factory.yml")), Vec::new());
}

/// The lines at which a run that is not of a pull request can end another.
fn ends_on_main(text: &str) -> Vec<usize> {
    problems(text)
        .into_iter()
        .filter(|(_, said)| said.contains("can end another one on `main`"))
        .map(|(line, _)| line)
        .collect()
}

#[test]
fn refuses_a_run_that_can_end_another_on_main() {
    assert_eq!(ends_on_main(ONE_FOR_MAIN), [6]);
    let (_, said) = problems(ONE_FOR_MAIN).pop().unwrap();
    assert!(said.contains("|| github.run_id }}`"), "{said}");
    assert!(said.contains("`cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}`"), "{said}");
    assert!(said.contains("only where a newer run answers for the older one"), "{said}");
    assert!(said.contains("one that waits still loses its place"), "{said}");

    for on in ["on: push", "on: [workflow_dispatch]", "'on':\n  schedule:", "on:\n  workflow_run:"] {
        for concurrency in [
            "concurrency: { group: x, cancel-in-progress: true }",
            "concurrency: { cancel-in-progress: true, group: x }",
            "\"concurrency\": { \"group\": \"x\", \"cancel-in-progress\": true }",
            "concurrency:\n  'group': 'x-${{ github.ref }}'\n  'cancel-in-progress': 'true'",
            "concurrency:\n  cancel-in-progress: true\n  group: x-${{ github.ref }}",
            "concurrency:\n  \"cancel-in-progress\" : true\n  \"group\" : x",
            "jobs:\n  a:\n    concurrency:\n      group: x\n      cancel-in-progress: true",
            // A run by hand of the commit that is being measured has the same one.
            "concurrency:\n  group: x-${{ github.sha }}\n  cancel-in-progress: true",
            // The run's number is not in the group, or only for some of the runs.
            "concurrency:\n  group: x-github.run_id\n  cancel-in-progress: true",
            "concurrency:\n  group: x # ${{ github.run_id }}\n  cancel-in-progress: true",
            "concurrency:\n  group: x-${{ github.ref || github.run_id }}\n  cancel-in-progress: true",
            "concurrency:\n  group: x-${{ github.event.label && (github.head_ref || github.run_id) }}\n  cancel-in-progress: true",
            "concurrency:\n  group: x-${{ github.run_id == '1' }}\n  cancel-in-progress: true",
            // It is `main` that it ends them on.
            "concurrency:\n  group: x\n  cancel-in-progress: ${{ github.ref == 'refs/heads/main' }}",
            "concurrency:\n  group: x\n  cancel-in-progress: ${{ github.ref != 'refs/heads/main' || true }}",
        ] {
            let text = format!("{on}\n{concurrency}\n");
            assert_eq!(ends_on_main(&text).len(), 1, "{text}");
        }
    }
}

#[test]
fn passes_a_workflow_whose_runs_on_main_end_none() {
    for concurrency in [
        "  group: x-${{ github.run_id }}\n  cancel-in-progress: true",
        "  cancel-in-progress: true\n  'group': \"x-${{ github.head_ref || github.run_id }}\"",
        "  group: x-${{ github.event.pull_request.head.sha || format('{0}', github.run_id) }}\n  cancel-in-progress: true",
        "  group: >-\n    x-${{ github.event.pull_request &&\n    github.sha || github.run_id }}\n  cancel-in-progress: true",
        "  group: x\n  cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}",
        "  group: x\n  \"cancel-in-progress\": \"${{github.event_name == 'pull_request'}}\"",
        "  cancel-in-progress: false\n  group: x",
        "  group: x",
        "  x",
    ] {
        let text = format!("on: [push, workflow_dispatch]\nconcurrency:\n{concurrency}\njobs:\n");
        assert_eq!(ends_on_main(&text), [0; 0], "{text}");
    }
    let of_a_pull_request = ONE_FOR_MAIN.replace("  push:\n    branches: [main]\n", "");
    assert_eq!(ends_on_main(&of_a_pull_request), [0; 0]);

    let dir = crate::own_tree::file(crate::workflows::DIR);
    let files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|file| file.unwrap().path()).collect();
    assert!(files.len() > 10, "{files:?}");
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(ends_on_main(&text), [0; 0], "{file:?}");
    }
}

/// Another label than the sign-off's ends no run, builds nothing, and leaves no check with the builds' name, not even a
/// skipped one, which would hide what they said (specs/tla/BuildTime.tla).
#[test]
fn only_the_sign_offs_label_starts_the_clean_builds_again() {
    let text = crate::scan::strip_hash_comments(&workflow("build-time.yml"));
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("types: [opened, reopened, synchronize, labeled, unlabeled]"), "{words}");
    // On a pull request, no label (a push) or the sign-off's: one group for the commit. Any other label, and every run
    // that is not of a pull request: a group of the run's own.
    assert!(
        words.contains(
            "concurrency: group: >- build-time-${{ github.ref }}-${{ github.event.pull_request.head.sha || github.run_id }}${{ github.event.label && github.event.label.name != \
             'build-time-signed-off' && format('-{0}', github.run_id) || '' }} cancel-in-progress: true"
        ),
        "{words}"
    );
    let builds = "!github.event.label || github.event.label.name == 'build-time-signed-off'";
    assert!(
        words.contains(&format!(
            "clean-build: name: >- ${{{{ ({builds}) && 'clean-build' || 'clean-build (not for this label)' }}}} \
             env: BUILDS: >- ${{{{ {builds} }}}}"
        )),
        "{words}"
    );
    let steps = words.split_once(" steps: ").expect("steps").1;
    let named = steps.matches("- name: ").count() + steps.matches("- uses: ").count();
    assert!(named > 0, "{steps}");
    assert_eq!(steps.matches(" if: env.BUILDS == 'true' ").count(), named, "{steps}");
    assert_eq!(words.matches(" steps: ").count(), 1, "one job: {words}");
}
