use super::super::downloads::own_key;
use super::{jobs, problems};
use crate::test_programs::program;

/// live.yml as it was when run 51214482691 went red over a site that was fine.
const LIVE: &str = r#"name: Live

on:
  workflow_run:
    workflows: [Deploy]
    types: [completed]
    branches: [main]
  workflow_dispatch:

permissions:
  contents: read

jobs:
  look:
    # Only after a deploy that put something live. The deploy runs on main alone, and so does this: it checks out main
    # as it is, never what a pull request wrote.
    if: github.ref == 'refs/heads/main' && (github.event_name == 'workflow_dispatch' || github.event.workflow_run.conclusion == 'success')
    runs-on: ${{ vars.WEFT_LINUX_RUNNER || 'ubuntu-latest' }}
    timeout-minutes: 8
    steps:
      - uses: actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09 # v5.1.0
        with:
          sparse-checkout: web
          persist-credentials: false
      - uses: actions/setup-node@49933ea5288caeca8642d1e84afbd3f7d6820020 # v4.4.0
        with:
          node-version-file: web/.node-version
"#;

fn workflow(file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows");
    std::fs::read_to_string(root.join(file)).expect(file)
}

#[test]
fn refuses_the_look_that_checked_out_the_newest_main() {
    let found = problems(LIVE);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, 21);
    assert!(found[0].1.contains("checks out no `ref`"), "{found:?}");
}

#[test]
fn passes_a_checkout_that_names_its_commit() {
    let named = |value: &str| {
        LIVE.replace("sparse-checkout: web\n", &format!("sparse-checkout: web\n          ref: {value}\n"))
    };
    assert_eq!(problems(&named("${{ github.event.workflow_run.head_sha }}")), Vec::new());
    for nothing in ["", "''", "# the newest"] {
        assert_eq!(problems(&named(nothing)).len(), 1, "{nothing}");
    }
    assert_eq!(problems(&workflow("deploy.yml")), Vec::new());
}

#[test]
fn reads_every_way_to_say_what_starts_a_workflow() {
    let steps = "jobs:\n  j:\n    steps:\n      - uses: actions/checkout@v5\n";
    for (on, refused) in [
        ("on: workflow_run\n", 1),
        ("on: [push, workflow_run]\n", 1),
        ("'on':\n  workflow_run: # after CI\n    workflows: [CI]\n", 1),
        ("on:\n  push:\n  # not workflow_run\n", 0),
        ("on: push # not workflow_run\nenv:\n  WHY: workflow_run\n", 0),
    ] {
        assert_eq!(problems(&format!("{on}{steps}")).len(), refused, "{on}");
    }
}

/// What a line of a workflow says after `key`.
fn said<'a>(text: &'a str, key: &str) -> &'a str {
    text.lines().find_map(|line| line.trim_start().strip_prefix(key)).unwrap_or_default().trim()
}

/// Nothing but the Deploy run's name says which commit it put live: its head is main as it was when GitHub made the run.
#[test]
fn the_look_is_at_the_commit_the_deploy_put_live() {
    let (deploy, live) = (workflow("deploy.yml"), workflow("live.yml"));
    assert!(!said(&deploy, "DEPLOY_SHA:").is_empty());
    assert_eq!(said(&deploy, "run-name:"), format!("Deploy {}", said(&deploy, "DEPLOY_SHA:")));
    assert_eq!(said(&live, "DEPLOY_NAME:"), "${{ github.event.workflow_run.display_title }}");
    assert_eq!(said(&live, "ref:"), "${{ steps.commit.outputs.sha || github.sha }}");

    let look = jobs(&live).into_iter().find(|job| job.name == "look").unwrap();
    let step = look.steps.iter().find(|step| step.env.iter().any(|(key, _)| key == "DEPLOY_NAME")).unwrap();
    // What `ref:` reads: under any other name it is empty, and the look is at the newest main.
    let lines: Vec<&str> = live.lines().collect();
    assert_eq!(own_key(step, &lines, "id"), Some("commit"));
    let commit = "7703952f0c1d2e3f405162738495a6b7c8d9e0f1";
    // By hand there is no deploy to name a commit, and the look is at main as it is.
    for (name, sha) in [(format!("Deploy {commit}"), commit), (String::new(), "")] {
        let out = std::env::temp_dir().join(format!("weft-live-commit-{}-{}", std::process::id(), sha.len()));
        let ran = program("bash")
            .args(["-eo", "pipefail", "-c", step.run.as_deref().unwrap()])
            .env("DEPLOY_NAME", &name)
            .env("GITHUB_OUTPUT", &out)
            .status()
            .unwrap();
        assert!(ran.success());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), format!("sha={sha}\n"), "{name}");
        std::fs::remove_file(&out).unwrap();
    }
}

/// `LiveLookMC.must-fail-cancels.cfg`: a look that ends another one can end the one at what is live.
#[test]
fn no_look_ends_another() {
    assert_eq!(said(&workflow("live.yml"), "concurrency:"), "");
    assert!(!workflow("live.yml").contains("cancel-in-progress"));
}
