//! What decision 0267 holds of the workflows themselves: whose code the job runs that runs a red `main` again, whose code
//! lets a commit named by hand through to the deploy, and that a test is run again nowhere else.

use super::jobs;

fn read(file: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    std::fs::read_to_string(root.join(file)).expect(file)
}

/// It may start any workflow of ours, so nothing but `main`'s script is there for it to run, and it opens no issue.
#[test]
fn the_job_runs_mains_script_and_takes_only_a_number_from_the_run() {
    let text = read(".github/workflows/main-again.yml");
    let job = text.split_once("\njobs:\n").expect("jobs").1;
    let refs: Vec<&str> = job.lines().map(str::trim).filter(|line| line.starts_with("ref:")).collect();
    assert_eq!(refs, ["ref: main"]);
    let (asks, steps) = job.split_once("    steps:\n").expect("steps");
    let read: Vec<&str> = steps.lines().filter(|line| line.contains("github.event")).map(str::trim).collect();
    assert_eq!(read, ["RUN: ${{ github.event.workflow_run.id }}"]);
    for asked in ["conclusion == 'failure'", "run_attempt == 1", "full_name == github.repository"] {
        assert!(asks.contains(asked), "{asked}");
    }
    assert!(asks.contains("issues: read") && !asks.contains("issues: write"), "{asks}");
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
        "xtask/src/rust_tests.rs",
        "xtask/src/coverage.rs",
    ] {
        assert!(!read(file).contains("retries"), "{file} runs a failed test again (decision 0267)");
    }
    let nextest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.config/nextest.toml");
    assert!(!nextest.exists(), "add it to the files above: its `retries` runs a failed test again");
}
