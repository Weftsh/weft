//! `main` on a Mac after a merge (issue 1009): when `mac.yml` runs there, and what its job `mac-report` says of a run that
//! failed, or that passed near a limit (issue 1112). The step is the workflow's own, run with a `gh` that answers from files, through jq as GitHub's does.

use crate::temp_folder::TempFolder;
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

/// Of a run that passed: how long GitHub says its two steps with a limit took, one after the other.
fn passed(check: u64, tests: u64) -> String {
    let at = |seconds: u64| format!("2026-12-25T06:{:02}:{:02}Z", seconds / 60, seconds % 60);
    let step = |name: &str, from: u64, to: u64| {
        let (from, to) = (at(from), at(to));
        format!(
            r#"{{"name": "{name}", "conclusion": "success", "started_at": "{from}", "completed_at": "{to}"}}"#
        )
    };
    let steps = [
        // Longer than either limit, and with none of its own.
        step("Caddy's archive", 0, 1500),
        step("cargo xtask check", 1500, 1500 + check),
        step("The tests of xtask", 1500 + check, 1500 + check + tests),
        r#"{"name": "Post Run actions/cache", "conclusion": "skipped", "started_at": null, "completed_at": null}"#
            .to_owned(),
    ];
    format!(r#"{{"jobs": [{{"name": "mac", "conclusion": "success", "steps": [{}]}}]}}"#, steps.join(", "))
}

/// What the step `name` of the job on the Mac has under `key`.
fn of_the_step(name: &str, key: &str) -> String {
    let jobs = jobs(MAC);
    let (_, step) = job(&jobs, "mac").body.split_once(&format!("- name: {name}\n")).unwrap();
    let step = step.split("\n      - ").next().unwrap();
    let value = step.lines().find_map(|line| line.strip_prefix(&format!("        {key}: ")));
    value.unwrap_or_else(|| panic!("{name} has no {key} of its own")).to_owned()
}

/// The limits of the check and of the tests, in minutes, as their steps have them.
fn limits() -> [u64; 2] {
    ["cargo xtask check", "The tests of xtask"]
        .map(|name| of_the_step(name, "timeout-minutes").parse().unwrap())
}

/// The report checks nothing out, so its step has the limits written down again.
fn limits_the_report_knows() -> String {
    let jobs = jobs(MAC);
    let limits = job(&jobs, "mac-report").body.lines().find_map(|line| line.trim().strip_prefix("LIMITS: '"));
    limits.and_then(|limits| limits.strip_suffix('\'')).unwrap_or_default().to_owned()
}

/// The commit a Mac had, which is not the run's own.
const HAD: &str = "2222222222222222222222222222222222222222";

/// Whether the report's step went well, and what it asked GitHub, which answers `run` and `issues`, or nothing at all.
fn report(name: &str, run: Option<&str>, issues: Option<&str>) -> (bool, String) {
    report_on(HAD, name, run, issues)
}

fn report_on(had: &str, name: &str, run: Option<&str>, issues: Option<&str>) -> (bool, String) {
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
        .env("LIMITS", limits_the_report_knows())
        .env("COMMIT", had)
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

/// On `main` a push waits for the run before it, and on a pull request ends none: as in ci.yml, whose lines a model holds.
#[test]
fn a_push_to_main_ends_no_run_that_is_going() {
    let queue = |text: &str| {
        let (_, rest) = text.split_once("\nconcurrency:\n").unwrap();
        rest.split_once("\n\n").unwrap().0.to_owned()
    };
    assert_eq!(
        queue(MAC),
        "  group: >-\n    mac-${{ github.ref }}${{ github.event.pull_request && format('-{0}', \
         github.event.pull_request.head.sha) || '' }}\n  cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}"
    );
    assert_eq!(queue(MAC).replace("mac-", "ci-"), queue(CI));
}

/// GitHub starts the runs of two pushes in any order, and the last to come takes the newest one's place. On `main` it checks
/// `main` as it is then (decision 2199, `specs/tla/MacRunsMC.must-fail-own.cfg`), and elsewhere, with no `ref`, its own commit.
#[test]
fn a_run_of_main_checks_main_as_it_is_and_hands_on_which_commit_that_was() {
    let jobs = jobs(MAC);
    let mac = job(&jobs, "mac");
    let refs = mac.steps.iter().flat_map(|step| &step.with).filter(|(key, _)| key == "ref");
    let refs: Vec<_> = refs.map(|(_, value)| value.as_str()).collect();
    assert_eq!(refs, ["${{ github.ref == 'refs/heads/main' && 'main' || '' }}"]);
    let [checkout, said, ..] = &mac.steps[..] else { panic!("a checkout, and what it was") };
    assert!(checkout.uses.as_deref().is_some_and(|uses| uses.starts_with("actions/checkout@")));
    let run: Vec<_> = said.run.as_deref().unwrap_or_default().lines().map(str::trim).collect();
    assert_eq!(run, ["commit=$(git rev-parse HEAD)", r#"echo "commit=$commit" >> "$GITHUB_OUTPUT""#]);
    assert!(mac.body.contains("\n    outputs:\n      commit: ${{ steps.code.outputs.commit }}\n"));
    assert!(mac.body.contains("\n      - id: code\n"));
    for name in ["mac-report", "mac-again"] {
        assert!(
            job(&jobs, name).body.contains("\n          COMMIT: ${{ needs.mac.outputs.commit }}\n"),
            "{name}"
        );
    }
}

/// Whether the step `Caddy` takes the archive on a checkout whose `mac.yml` names `pinned`, in a run whose own names `own`.
fn takes_the_caddy(pinned: impl Fn(&str) -> String, own: impl Fn(&str) -> String) -> bool {
    let jobs = jobs(MAC);
    let mut runs = job(&jobs, "mac").steps.iter().filter_map(|step| step.run.as_deref());
    let step = runs.find(|run| run.contains("shasum")).unwrap();
    let dir = TempFolder::new("mac-caddy");
    std::fs::create_dir_all(dir.join(".github/workflows")).unwrap();
    std::fs::write(dir.join("caddy"), "#!/bin/sh\necho v2\n").unwrap();
    std::fs::set_permissions(dir.join("caddy"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let packs = "tar -czf caddy.tar.gz caddy && rm caddy && shasum -a 256 caddy.tar.gz";
    let packed = program("bash").args(["-ec", packs]).current_dir(&dir).output().unwrap();
    let said = String::from_utf8(packed.stdout).unwrap();
    let sum = said.split_whitespace().next().unwrap();
    std::fs::write(dir.join(".github/workflows/mac.yml"), pinned(sum)).unwrap();
    let out = program("bash")
        .args(["-eo", "pipefail", "-c", step])
        .current_dir(&dir)
        .env("CADDY_SHA256", own(sum))
        .env("RUNNER_TEMP", dir.as_os_str())
        .env("GITHUB_PATH", dir.join("path"))
        .output()
        .unwrap();
    let on_the_path = dir.join("path").exists();
    assert_eq!(out.status.success(), on_the_path, "{out:?}");
    on_the_path
}

/// The version is the checkout's, so the sum is too. With its own, a run that waited while a push moved Caddy failed on
/// the right archive (issue 2255).
#[test]
fn the_caddy_is_checked_against_the_sum_of_the_code_that_is_checked_out() {
    let old = || "0".repeat(64);
    let (_, pinned) = MAC.split_once("\n      CADDY_SHA256: ").unwrap();
    let pins = |sum: &str| MAC.replace(&pinned[..64], sum);
    assert!(takes_the_caddy(pins, |_| old()), "the checkout's sum, whatever the run's own is");
    assert!(!takes_the_caddy(|_| pins(&old()), str::to_owned), "not the archive the checkout names");
    assert!(!takes_the_caddy(|_| "env:\n".to_owned(), str::to_owned), "a checkout that names no sum");
}

/// The limits and the report know the steps by name alone: with `run: "true"` in both, the Mac would be green having checked nothing.
#[test]
fn the_two_steps_run_the_check_and_the_tests_of_xtask() {
    assert_eq!(of_the_step("cargo xtask check", "run"), "cargo xtask check");
    let tests = of_the_step("The tests of xtask", "run");
    assert!(tests.starts_with("cargo nextest run -p xtask --"), "all of them, by no name: {tests}");
}

/// A job that its own limit ends is `cancelled`, as is one no Mac took. A step that its limit ends has failed.
#[test]
fn tests_that_hang_fail_before_the_job_is_ended() {
    let jobs = jobs(MAC);
    let body = &job(&jobs, "mac").body;
    let whole = body.lines().find_map(|line| line.strip_prefix("    timeout-minutes: ")).unwrap();
    // The second runs after the first failed too.
    let both: u64 = limits().iter().sum();
    assert!(both < whole.parse().unwrap(), "{both} minutes, and the setup before them");
}

#[test]
fn the_report_knows_the_limits_the_steps_have() {
    let [check, tests] = limits();
    assert_eq!(
        limits_the_report_knows(),
        format!(r#"{{"cargo xtask check": {check}, "The tests of xtask": {tests}}}"#)
    );
}

/// 279 of 300 seconds and 787 of 840 (run 51739766939) were said nowhere, and the run before had failed.
#[test]
fn a_run_that_passed_near_a_limit_opens_one_issue_and_the_next_one_adds_to_it() {
    // Four fifths of each, in seconds.
    let [check, tests] = limits().map(|minutes| minutes * 48);
    let (ok, first) = report("near", Some(&passed(check + 1, tests)), Some(NO_ISSUE));
    assert!(ok, "{first}");
    let took = format!("\n- cargo xtask check: {} of {} seconds\n", check + 1, limits()[0] * 60);
    for says in [
        "-X POST repos/Weftsh/weft/issues -f title=The Mac run of main is near its limit -f body=",
        "labels[]=needs-check",
        "https://github.com/Weftsh/weft/actions/runs/77",
        "on `2222222222222222222222222222222222222222`:",
        &took,
    ] {
        assert!(first.contains(says), "{says}: {first}");
    }
    assert!(!first.contains("The tests of xtask:"), "only what is near: {first}");
    assert!(!first.contains("Caddy") && !first.contains("Post Run"), "only what has a limit: {first}");

    let open = r#"[{"number": 6, "title": "The Mac run of main failed"},
        {"number": 8, "title": "The Mac run of main is near its limit"}]"#;
    let (ok, second) = report("near-again", Some(&passed(check + 1, tests + 1)), Some(open));
    assert!(ok && second.contains("-X POST repos/Weftsh/weft/issues/8/comments"), "{second}");
    assert!(second.contains(&took) && second.contains("\n- The tests of xtask: "), "{second}");
    assert!(!second.contains("title="), "never a second issue while the first is open: {second}");

    let (ok, under) = report("under", Some(&passed(check, tests)), Some(NO_ISSUE));
    assert!(ok && !under.contains("-X "), "{under}");
}

#[test]
fn a_failed_run_opens_one_issue_and_the_next_one_adds_to_it() {
    let (ok, first) = report("first", Some(FAILED), Some(NO_ISSUE));
    assert!(ok, "{first}");
    for says in [
        "-X POST repos/Weftsh/weft/issues -f title=The Mac run of main failed -f body=",
        "labels[]=needs-check",
        "https://github.com/Weftsh/weft/actions/runs/77",
        "on `2222222222222222222222222222222222222222`:",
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

/// A Mac that was lost on the way fails the job and none of its steps, and hands on no commit.
#[test]
fn a_run_whose_mac_was_lost_is_reported_without_a_step() {
    let lost = r#"{"jobs": [{"name": "mac", "conclusion": "failure", "steps": [{"name": "Set up job", "conclusion": "success"}]}]}"#;
    let (ok, asked) = report_on("", "lost", Some(lost), Some(NO_ISSUE));
    assert!(ok && asked.contains("title=") && asked.contains("\n- none of its steps"), "{asked}");
    let own = "of `1111111111111111111111111111111111111111` and did not say which commit it had:";
    assert!(asked.contains(own), "the run's own, and not as one a Mac had: {asked}");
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
        Some(
            "${{ !cancelled() && github.ref == 'refs/heads/main' && (needs.mac.result == 'failure' || needs.mac.result == 'success') }}"
        )
    );
    assert!(report.steps.iter().all(|step| step.uses.is_none()), "it checks nothing out");
    assert!(jobs.iter().all(|job| !job.needs.iter().any(|needed| needed == "mac-report")));
}

/// The job that asks for the next run (decision 1011) may start any workflow of ours: it runs on `main` alone, and one
/// script, which is `main`'s own. Skipped elsewhere, it takes no runner. What it does is in `tools/lib/mac-again_test.sh`.
#[test]
fn the_next_run_is_asked_for_on_main_alone_by_mains_own_script_and_nothing_waits_for_it() {
    let jobs = jobs(MAC);
    let again = job(&jobs, "mac-again");
    assert_eq!(again.needs, ["mac"]);
    assert_eq!(
        again.if_condition.as_deref(),
        Some("${{ always() && github.repository == 'Weftsh/weft' && github.ref == 'refs/heads/main' }}")
    );
    let [checkout, script] = &again.steps[..] else { panic!("one checkout and one script") };
    assert!(checkout.uses.as_deref().is_some_and(|uses| uses.starts_with("actions/checkout@")));
    assert!(checkout.with.contains(&("ref".to_owned(), "main".to_owned())), "{:?}", checkout.with);
    assert_eq!(script.run.as_deref().map(str::trim), Some("tools/lib/mac-again.sh"));
    assert!(jobs.iter().all(|job| !job.needs.iter().any(|needed| needed == "mac-again")));
    // What a merge or a deploy waits for is not in this file, and names neither it nor its runs.
    assert!(!CI.contains("mac-again") && !job(&jobs, "mac").body.contains("permissions:"));
}

/// A run whose count is lost is a first one, and then they never end (`specs/tla/MacRunsMC.must-fail-forgets.cfg`).
#[test]
fn the_count_goes_from_run_to_run_up_to_the_models_last() {
    let inputs = event(MAC, "workflow_dispatch");
    assert!(inputs.starts_with(&["inputs:", "count:"]) && inputs.contains(&r#"default: "1""#), "{inputs:?}");
    let jobs = jobs(MAC);
    assert!(job(&jobs, "mac-again").body.contains("COUNT: ${{ inputs.count || '1' }}"));

    let last = |text: &str, before: &str| {
        text.lines().find_map(|line| line.trim().strip_prefix(before)).unwrap().to_owned()
    };
    let model = last(include_str!("../../specs/tla/MacRunsMC.cfg"), "Tries = ");
    assert_eq!(last(include_str!("../../tools/lib/mac-again.sh"), "tries="), model);
}
