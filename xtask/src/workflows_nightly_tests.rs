//! The night's heavy suites (decision 0243): what `nightly.yml` starts, and what `heavy.yml` says of a red one.

use std::path::Path;
use std::process::Command;

use super::jobs;

const HEAVY: &str = include_str!("../../.github/workflows/heavy.yml");
const NIGHTLY: &str = include_str!("../../.github/workflows/nightly.yml");

/// The one script of `job`, as its workflow writes it.
fn script(text: &str, job: &str) -> String {
    let jobs = jobs(text);
    let job = jobs.iter().find(|found| found.name == job).unwrap();
    job.steps.iter().find_map(|step| step.run.clone()).unwrap()
}

/// Runs `script` with a `gh` that writes down what it is asked and answers from files, and says what it was asked.
fn run(name: &str, script: &str, env: &[(&str, &str)], open_issues: &str) -> String {
    let dir = std::env::temp_dir().join(format!("xtask-nightly-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("jobs"), "fuzz (router)\nzap\n").unwrap();
    std::fs::write(dir.join("issues"), open_issues).unwrap();
    let gh = r#"#!/usr/bin/env bash
printf '%s\n' "$*" >> "$HERE/asked"
case "$*" in
  *"/attempts/"*) cat "$HERE/jobs" ;;
  *"creator="*) cat "$HERE/issues" ;;
esac
"#;
    write_program(&dir.join("gh"), gh);
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let out = Command::new("bash")
        .args(["-eo", "pipefail", "-c", script])
        .env("PATH", path)
        .env("HERE", &dir)
        .env("GITHUB_REPOSITORY", "Weftsh/weft")
        .env("GITHUB_SERVER_URL", "https://github.com")
        .env("GITHUB_RUN_ID", "77")
        .env("GITHUB_RUN_ATTEMPT", "1")
        .env("GITHUB_SHA", "1111111111111111111111111111111111111111")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let asked = std::fs::read_to_string(dir.join("asked")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    asked
}

fn write_program(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The jobs a person picks by a word, `mutants` for one.
fn suites() -> Vec<String> {
    let list = HEAVY.split_once("space-separated (").unwrap().1.split_once(')').unwrap().0;
    list.split(' ').map(str::to_owned).collect()
}

#[test]
fn every_suite_runs_each_night_but_the_mutants_which_run_once_a_week() {
    let start = script(NIGHTLY, "start");
    let crons: Vec<&str> = NIGHTLY
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- cron: \"")?.strip_suffix('"'))
        .collect();
    let [night, week] = crons[..] else { panic!("one line for the nights and one for the week: {crons:?}") };

    let nightly = run("night", &start, &[("SCHEDULE", night)], "");
    assert!(nightly.contains("actions/workflows/heavy.yml/dispatches -f ref=main"), "{nightly}");
    let asked = nightly.split_once("inputs[suites]=").unwrap().1.trim();
    let mut but_mutants = suites();
    but_mutants.retain(|suite| suite != "mutants");
    assert_eq!(asked.split(' ').collect::<Vec<_>>(), but_mutants);

    // By hand there is no schedule, and it is a night like any other.
    assert_eq!(run("hand", &start, &[("SCHEDULE", "")], ""), nightly);

    let weekly = run("week", &start, &[("SCHEDULE", week)], "");
    assert!(weekly.contains("inputs[suites]=all"), "{weekly}");
}

#[test]
fn the_report_waits_for_every_other_job() {
    let jobs = jobs(HEAVY);
    let report = jobs.iter().find(|job| job.name == "report").unwrap();
    let others: Vec<&str> =
        jobs.iter().map(|job| job.name.as_str()).filter(|name| *name != "report").collect();
    assert_eq!(report.needs, others, "a suite the report does not wait for goes red with nobody told");
}

#[test]
fn a_red_night_opens_one_issue_and_the_next_one_adds_to_it() {
    let report = script(HEAVY, "report");
    let first = run("first", &report, &[], "");
    assert!(first.contains("title=Nightly suites failed on main"), "{first}");
    assert!(first.contains("labels[]=needs-check"), "{first}");
    assert!(first.contains("- fuzz (router)\n- zap"), "names each job that failed: {first}");
    assert!(first.contains("https://github.com/Weftsh/weft/actions/runs/77"), "{first}");

    let second = run("second", &report, &[], "512\n");
    assert!(second.contains("issues/512/comments"), "{second}");
    assert!(!second.contains("title="), "never a second issue while the first is open: {second}");
}

/// What the walk found is on its run's page and in its artifact, whether or not it went well, and never the folder that
/// holds the keys it made up: the run is anybody's to read.
#[test]
fn a_walk_that_failed_says_what_failed_on_its_own_run_and_keeps_no_keys() {
    let (_, walk) = HEAVY.split_once("\n  walk:\n").unwrap();
    let (walk, _) = walk.split_once("\n  report:\n").unwrap();
    let (_, after) = walk.split_once("tools/walk.sh steps").unwrap();
    let steps: Vec<&str> = after.split("\n      - ").skip(1).collect();
    let [page, kept] = steps[..] else { panic!("the page and what is kept: {steps:?}") };
    assert!(page.contains("if: always()") && page.contains("tools/walk/page.mjs"), "{page}");
    assert!(page.contains(">> \"$GITHUB_STEP_SUMMARY\""), "{page}");
    assert!(kept.contains("if: always()") && kept.contains("retention-days: 14"), "{kept}");
    let folders: Vec<&str> =
        kept.lines().filter_map(|line| line.trim().strip_prefix("target/walk/")).collect();
    assert_eq!(folders, ["steps.txt", "said", "norm", "shots", "stack"]);
}

/// The page itself: what it says of each result, and of a walk that never started.
#[test]
fn the_walks_page_passes_its_own_tests() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/walk/page.test.mjs");
    let ran = Command::new("node").arg("--test").arg(tests).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stdout));
}

/// What the walk's areas import is there, and Stripe's stand-in collects what Stripe would: a walk was the first to
/// miss a name that had moved to another file.
#[test]
fn the_walks_areas_find_what_they_import_and_stripes_stand_in_takes_a_discount_off() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/walk/stand-ins.test.mjs");
    let ran = Command::new("node").arg("--test").arg(tests).output().unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stdout));
}
