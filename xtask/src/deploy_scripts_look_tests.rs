//! `live-look.sh` as live.yml runs it, held to `specs/tla/LiveLook.tla`: which looks are made, and which count.

use super::build_tests::{GitHub, said};

/// The jobs of a Deploy run: `find` passed, `deploy` as said (GitHub's status and conclusion).
fn jobs(github: &GitHub, run: u32, status: &str, conclusion: &str) {
    github.says(
        &format!("actions/runs/{run}/jobs"),
        &format!(
            r#"{{"jobs":[{{"name":"find","status":"completed","conclusion":"success"}},{{"name":"deploy","status":"{status}","conclusion":{conclusion}}}]}}"#
        ),
    );
}

/// Deploy's runs, newest first, each `(number, status, repository)`; a run's id is ten times its number.
fn runs(github: &GitHub, runs: &[(u32, &str, &str)]) {
    let runs: Vec<String> = runs
        .iter()
        .map(|(number, status, repository)| {
            format!(
                r#"{{"id":{number}0,"run_number":{number},"status":"{status}","head_branch":"main","head_repository":{{"full_name":"{repository}"}}}}"#
            )
        })
        .collect();
    github.says("actions/workflows/deploy.yml/runs", &format!(r#"{{"workflow_runs":[{}]}}"#, runs.join(",")));
}

const OURS: &str = "Weftsh/weft";

/// A run whose build a newer push took over is green too, and put nothing live.
#[test]
fn looks_only_after_a_deploy_that_put_something_live() {
    let github = GitHub::new("look-put-live");
    for (conclusion, live) in [(r#""success""#, "live=true\n"), (r#""skipped""#, "live=false\n")] {
        jobs(&github, 40, "completed", conclusion);
        let out = github.run("live-look.sh", &["put-live", "40"], false);
        assert!(out.status.success(), "{}", said(&out));
        assert_eq!(String::from_utf8_lossy(&out.stdout), live, "{conclusion}");
    }
    let by_hand = github.run("live-look.sh", &["put-live", ""], false);
    assert_eq!(String::from_utf8_lossy(&by_hand.stdout), "live=true\n");
    // GitHub that does not say is no answer.
    assert!(!github.run("live-look.sh", &["put-live", "41"], false).status.success());
}

/// Whether a look of deploy number 4 that failed is left to a newer deploy.
fn left(github: &GitHub) -> bool {
    let out = github.run("live-look.sh", &["judge", "4"], false);
    assert_ne!(out.status.success(), said(&out).contains("::error::"), "{}", said(&out));
    out.status.success()
}

#[test]
fn counts_a_failed_look_when_no_newer_deploy_was_there() {
    let github = GitHub::new("look-counts");
    runs(&github, &[(4, "completed", OURS), (3, "completed", OURS)]);
    jobs(&github, 40, "completed", r#""success""#);
    jobs(&github, 30, "completed", r#""success""#);
    assert!(!left(&github));
    // A pull request from a fork whose branch is called main leaves runs beside ours.
    runs(&github, &[(5, "in_progress", "stranger/weft"), (4, "completed", OURS)]);
    assert!(!left(&github));
    // Nor does a newer one that never touched the site: CI failed, or a push after it took its build.
    runs(&github, &[(5, "completed", OURS), (4, "completed", OURS)]);
    jobs(&github, 50, "completed", r#""skipped""#);
    assert!(!left(&github));
    // Nobody but the person who asked answers for a look by hand.
    jobs(&github, 50, "completed", r#""success""#);
    assert!(!github.run("live-look.sh", &["judge", ""], false).status.success());
}

/// `LiveLookMC.must-fail-fails.cfg` and `LiveLookMC.must-fail-succeeded.cfg`.
#[test]
fn leaves_a_failed_look_to_a_newer_deploy_that_may_have_switched_the_site() {
    let github = GitHub::new("look-left");
    for status in ["queued", "pending", "in_progress"] {
        runs(&github, &[(5, status, OURS), (4, "completed", OURS)]);
        assert!(left(&github), "{status}");
    }
    // One that succeeded, and one that failed: its pages were served until it put the site back.
    for conclusion in [r#""success""#, r#""failure""#] {
        runs(&github, &[(6, "completed", OURS), (5, "completed", OURS), (4, "completed", OURS)]);
        jobs(&github, 60, "completed", r#""skipped""#);
        jobs(&github, 50, "completed", conclusion);
        assert!(left(&github), "{conclusion}");
    }
}
