//! What decisions 0267 and 2195 hold of the workflows themselves: what wakes the job that asks for what `main`'s newest
//! commit lost, whose code it runs, whose code lets a commit named by hand through to the deploy, and that a test is run again
//! nowhere else.

use super::jobs;

fn read(file: &str) -> String {
    std::fs::read_to_string(crate::own_tree::file(file)).expect(file)
}

/// It may start any workflow of ours, so nothing but `main`'s script is there for it to run, and it opens no issue.
#[test]
fn the_job_runs_mains_script_and_takes_nothing_from_the_run() {
    let text = read(".github/workflows/main-again.yml");
    let job = text.split_once("\njobs:\n").expect("jobs").1;
    let refs: Vec<&str> = job.lines().map(str::trim).filter(|line| line.starts_with("ref:")).collect();
    assert_eq!(refs, ["ref: main"]);
    let (asks, steps) = job.split_once("    steps:\n").expect("steps");
    let read: Vec<&str> = steps.lines().filter(|line| line.contains("github.event")).map(str::trim).collect();
    assert_eq!(read, Vec::<&str>::new());
    for asked in ["conclusion == 'failure'", "run_attempt == 1", "full_name == github.repository"] {
        assert!(asks.contains(asked), "{asked}");
    }
    assert!(asks.contains("issues: read") && !asks.contains("issues: write"), "{asks}");
}

/// A run of either queue whose place an older commit's took ends as cancelled, with nothing red before it (decision 2195,
/// specs/tla/MainDeploysMC.must-fail-before.cfg and MainDeploysMC.must-fail-deploys.cfg).
#[test]
fn a_run_of_main_that_was_cancelled_wakes_the_job() {
    let text = read(".github/workflows/main-again.yml");
    let (on, jobs) = text.split_once("\njobs:\n").expect("jobs");
    assert!(
        on.contains("    workflows: [CI, Deploy]\n    types: [completed]\n    branches: [main]\n"),
        "{on}"
    );
    let asks = jobs.split_once("    runs-on:").expect("the job's `if`").0;
    let cancelled = "(github.event.workflow_run.conclusion == 'cancelled' ||\n";
    assert!(asks.contains(cancelled) && !asks.contains("workflow_run.event =="), "{asks}");
}

/// Whoever may start a workflow may name any commit. Were `find-build.sh` that commit's own, it would let itself through to
/// the job that holds the key.
#[test]
fn a_commit_named_by_hand_is_judged_by_mains_script_before_any_of_it_is_checked_out() {
    let deploy = read(".github/workflows/deploy.yml");
    let find = jobs::jobs(&deploy).into_iter().find(|job| job.name == "find").expect("find");
    let judged = find
        .steps
        .iter()
        .position(|step| step.run.as_deref().is_some_and(|run| run.contains("find-build.sh")))
        .expect("find-build.sh");
    let refs = |steps: &[jobs::JobStep]| -> Vec<String> {
        steps
            .iter()
            .flat_map(|step| &step.with)
            .filter(|(key, _)| key == "ref")
            .map(|(_, it)| it.clone())
            .collect()
    };
    assert_eq!(refs(&find.steps[..judged]), ["${{ github.sha }}"]);
    assert_eq!(refs(&find.steps[judged..]), ["${{ env.DEPLOY_SHA }}"]);
}

/// A test that passes the second time inside a job is one nobody hears of.
#[test]
fn no_job_runs_a_test_again() {
    for file in [
        "web/dashboard/playwright.config.ts",
        "web/site/playwright.config.ts",
        ".github/workflows/ci.yml",
        ".config/nextest.toml",
        "xtask/src/rust_test_run.rs",
        "xtask/src/coverage.rs",
    ] {
        assert!(!read(file).contains("retries"), "{file} runs a failed test again (decision 0267)");
    }
}
