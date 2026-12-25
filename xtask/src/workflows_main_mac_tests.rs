//! `main` on a Mac after a merge (issue 1009): when `mac.yml` runs there, and what its job `mac-report` says of a run that
//! failed. The step is the workflow's own, run with a `gh` that answers from files, through jq as GitHub's does.

use crate::test_programs::program;
use std::os::unix::fs::PermissionsExt;

use super::{Job, jobs};

const MAC: &str = include_str!("../../.github/workflows/mac.yml");
const CI: &str = include_str!("../../.github/workflows/ci.yml");

const GH: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$*" >> asked
answer=none filter=.
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) filter="$2"; shift ;;
    -X) answer=written; shift ;;
    */actions/runs/77/attempts/2/jobs*) answer=jobs ;;
    *"/issues?state=open&"*) answer=issues ;;
  esac
  shift
done
[ -e "$answer" ] || { echo 'gh: Bad gateway (HTTP 502)' >&2; exit 1; }
jq -r "$filter" "$answer"
"#;

/// In the shape GitHub gave run 51621058935, which a Mac took, with a second step that failed.
const FAILED: &str = r#"{"jobs": [
  {"name": "mac", "conclusion": "failure", "steps": [
    {"name": "Set up job", "conclusion": "success"},
    {"name": "cargo xtask check", "conclusion": "failure"},
    {"name": "The tests of xtask", "conclusion": "failure"},
    {"name": "Post Run actions/cache", "conclusion": "skipped"}]},
  {"name": "mac-report", "conclusion": null, "steps": [{"name": "Set up job", "conclusion": "success"}]}]}"#;
const NO_ISSUE: &str = r#"[
  {"number": 5, "title": "The Mac run of main failed", "pull_request": {}},
  {"number": 4, "title": "Nightly suites failed on main"}]"#;
const AN_ISSUE: &str = r#"[{"number": 6, "title": "The Mac run of main failed"}]"#;

fn job<'a>(jobs: &'a [Job], name: &str) -> &'a Job {
    jobs.iter().find(|job| job.name == name).unwrap()
}

/// Whether the report's step went well, and what it asked GitHub, which answers `run` and `issues`, or nothing at all.
fn report(name: &str, run: Option<&str>, issues: Option<&str>) -> (bool, String) {
    let jobs = jobs(MAC);
    let step = job(&jobs, "mac-report").steps.iter().find_map(|step| step.run.as_deref()).unwrap();
    let dir = std::env::temp_dir().join(format!("xtask-main-mac-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("gh"), GH).unwrap();
    std::fs::set_permissions(dir.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("written"), r#"{"html_url": "https://github.com/Weftsh/weft/issues/9"}"#)
        .unwrap();
    for (file, answer) in [("jobs", run), ("issues", issues)] {
        if let Some(answer) = answer {
            std::fs::write(dir.join(file), answer).unwrap();
        }
    }
    let out = program("bash")
        .args(["-eo", "pipefail", "-c", step])
        .current_dir(&dir)
        .env("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()))
        .env("GITHUB_REPOSITORY", "Weftsh/weft")
        .env("GITHUB_SERVER_URL", "https://github.com")
        .env("GITHUB_RUN_ID", "77")
        .env("GITHUB_RUN_ATTEMPT", "2")
        .env("GITHUB_SHA", "1111111111111111111111111111111111111111")
        .output()
        .unwrap();
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    (out.status.success(), asked)
}

/// What `on` says of `event`: its lines but the comments, up to the next event.
fn event<'a>(text: &'a str, event: &str) -> Vec<&'a str> {
    let (_, on) = text.split_once("\non:\n").unwrap();
    let lines = on.lines().skip_while(|line| *line != format!("  {event}:")).skip(1);
    let lines = lines.take_while(|line| line.starts_with("    ")).map(str::trim);
    lines.filter(|line| !line.starts_with('#')).collect()
}

#[test]
fn a_push_to_main_runs_on_a_mac_for_the_folders_a_pull_request_does() {
    let pull_request = event(MAC, "pull_request");
    assert!(pull_request.starts_with(&["paths:"]) && pull_request.len() > 1, "{pull_request:?}");
    let push = event(MAC, "push");
    assert_eq!(push.split_first(), Some((&"branches: [main]", &pull_request[..])));
}

/// A push ends the run before it on a pull request, and on `main` waits for it: as in ci.yml, whose lines a model holds.
#[test]
fn a_push_to_main_ends_no_run_that_is_going() {
    let queue = |text: &str| {
        let (_, rest) = text.split_once("\nconcurrency:\n").unwrap();
        rest.split_once("\n\n").unwrap().0.to_owned()
    };
    assert_eq!(
        queue(MAC),
        "  group: mac-${{ github.ref }}\n  cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}"
    );
    assert_eq!(queue(MAC).replace("mac-", "ci-"), queue(CI));
}

/// A job that its own limit ends is `cancelled`, as is one no Mac took. A step that its limit ends has failed.
#[test]
fn tests_that_hang_fail_before_the_job_is_ended() {
    let jobs = jobs(MAC);
    let body = &job(&jobs, "mac").body;
    let minutes = |text: &str, indent: &str| -> Option<u32> {
        let key = format!("{indent}timeout-minutes: ");
        text.lines().find_map(|line| line.strip_prefix(&key)).map(|minutes| minutes.parse().unwrap())
    };
    let step = |run: &str| {
        let step = body.split("\n      - ").find(|step| step.contains(run)).unwrap();
        minutes(step, "        ").expect("a limit of its own")
    };
    // The second runs after the first failed too.
    let both = step("run: cargo xtask check") + step("run: cargo nextest run -p xtask");
    assert!(both < minutes(body, "    ").unwrap(), "{both} minutes, and the setup before them");
}

#[test]
fn a_failed_run_opens_one_issue_and_the_next_one_adds_to_it() {
    let (ok, first) = report("first", Some(FAILED), Some(NO_ISSUE));
    assert!(ok, "{first}");
    for says in [
        "-X POST repos/Weftsh/weft/issues -f title=The Mac run of main failed -f body=",
        "labels[]=needs-check",
        "https://github.com/Weftsh/weft/actions/runs/77",
        "`1111111111111111111111111111111111111111`",
        "\n- cargo xtask check\n- The tests of xtask\n",
    ] {
        assert!(first.contains(says), "{says}: {first}");
    }
    assert!(!first.contains("Set up job") && !first.contains("Post Run"), "only what failed: {first}");

    let (ok, second) = report("second", Some(FAILED), Some(AN_ISSUE));
    assert!(ok && second.contains("-X POST repos/Weftsh/weft/issues/6/comments"), "{second}");
    assert!(second.contains("\n- cargo xtask check\n- The tests of xtask\n"), "{second}");
    assert!(!second.contains("title="), "never a second issue while the first is open: {second}");
}

/// A Mac that was lost on the way fails the job and none of its steps.
#[test]
fn a_run_whose_mac_was_lost_is_reported_without_a_step() {
    let lost = r#"{"jobs": [{"name": "mac", "conclusion": "failure", "steps": [{"name": "Set up job", "conclusion": "success"}]}]}"#;
    let (ok, asked) = report("lost", Some(lost), Some(NO_ISSUE));
    assert!(ok && asked.contains("title=") && asked.contains("\n- none of its steps"), "{asked}");
}

#[test]
fn a_run_that_is_green_or_stopped_or_that_no_mac_took_writes_nothing() {
    let steps = r#"[{"name": "Set up job", "conclusion": "success"}]"#;
    for (name, conclusion, steps) in [
        ("green", "success", steps),
        ("stopped", "cancelled", steps),
        // As GitHub gave run 51609305970.
        ("no-mac", "cancelled", "[]"),
        // As when GitHub starts no job at all.
        ("not-started", "failure", "[]"),
    ] {
        let run =
            format!(r#"{{"jobs": [{{"name": "mac", "conclusion": "{conclusion}", "steps": {steps}}}]}}"#);
        let (ok, asked) = report(name, Some(&run), Some(NO_ISSUE));
        assert!(ok && !asked.contains("-X "), "{name}: {asked}");
    }
}

#[test]
fn a_report_that_github_does_not_answer_is_red_and_opens_nothing() {
    for (name, run, issues) in
        [("no-jobs", None, Some(NO_ISSUE)), ("no-issues", Some(FAILED), None), ("nothing", None, None)]
    {
        let (ok, asked) = report(name, run, issues);
        assert!(!ok && !asked.contains("-X "), "{name}: {asked}");
    }
}

/// Skipped, it takes no runner. Its `if` leaves out a run somebody stopped, and every ref but `main`: a pull request's
/// and a branch's started by hand.
#[test]
fn the_report_runs_on_main_alone_and_nothing_waits_for_it() {
    let jobs = jobs(MAC);
    let report = job(&jobs, "mac-report");
    assert_eq!(report.needs, ["mac"]);
    assert_eq!(
        report.if_condition.as_deref(),
        Some("${{ !cancelled() && github.ref == 'refs/heads/main' && needs.mac.result == 'failure' }}")
    );
    assert!(report.steps.iter().all(|step| step.uses.is_none()), "it checks nothing out");
    assert!(jobs.iter().all(|job| !job.needs.iter().any(|needed| needed == "mac-report")));
}
