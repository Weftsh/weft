//! The night's heavy suites (decision 0243): what `nightly.yml` starts, and what `heavy.yml` says of a red one.

use crate::test_programs::program;
use std::path::Path;

use super::{jobs, steps_of};

const HEAVY: &str = include_str!("../../.github/workflows/heavy.yml");
const NIGHTLY: &str = include_str!("../../.github/workflows/nightly.yml");
const WALK: &str = include_str!("../../.github/actions/walk/action.yml");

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
    let out = program("bash")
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

    // On Sunday the same, and the mutants in a run of their own: the other's report waits for no part of them (#1481).
    let weekly = run("week", &start, &[("SCHEDULE", week)], "");
    let mutants = nightly.replace(asked, "mutants");
    assert_eq!(weekly, format!("{nightly}{mutants}"));
}

/// The text of one job of the heavy suites, up to the next one.
fn heavy(job: &str) -> &'static str {
    let (_, text) = HEAVY.split_once(&format!("\n  {job}:\n")).unwrap();
    text.split_once("\n\n  ").map_or(text, |(job, _)| job)
}

/// Ten of the twenty runners were on them for over an hour, in the middle of the day's work (#1481).
#[test]
fn the_mutants_never_hold_more_than_three_runners() {
    let mutants = heavy("mutants");
    assert!(mutants.contains("\n      max-parallel: 3\n"), "{mutants}");
    // As many as `cargo xtask mutants --plan` says, however many the domain has by then.
    assert!(
        mutants.contains("\n        part: ${{ fromJSON(needs.mutants-plan.outputs.parts) }}\n"),
        "{mutants}"
    );
}

/// A Mac's `seq`, on Linux too: from 0 to -1 it counts down, where Linux's prints nothing (issue 1589).
const MACS_SEQ: &str = r#"seq() { local n=$1; echo "$n"; while ((n != $2)); do ((n < $2)) && n=$((n + 1)) || n=$((n - 1)); echo "$n"; done; }"#;

/// Every part the plan made is judged, the eleventh too, and with no plan nothing is.
#[test]
fn the_score_is_judged_on_every_part_the_plan_made() {
    let score = jobs(HEAVY).into_iter().find(|job| job.name == "mutation-score").unwrap();
    let judge =
        score.steps.iter().filter_map(|step| step.run.clone()).find(|run| run.contains("--judge")).unwrap();
    let judged = |of: &str| {
        let out = program("bash")
            .args(["-eo", "pipefail", "-c", &format!("{MACS_SEQ}\ncargo() {{ echo \"$*\"; }}\n{judge}")])
            .envs([("OF", of), ("RUNNER_TEMP", "/t")])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let twelve: Vec<String> = (0..12).map(|part| format!("/t/parts/mutants-{part}")).collect();
    assert_eq!(judged("12"), format!("xtask mutants --judge {}\n", twelve.join(" ")));
    assert_eq!(judged(""), "xtask mutants --judge\n");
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
    // Beside the checkout's, the one permission to read what earlier runs kept.
    assert!(
        walk.contains("\n    permissions:\n      contents: read\n      actions: read\n    steps:\n"),
        "{walk}"
    );
    let (_, after) = walk.split_once("uses: ./.github/actions/walk").unwrap();
    let steps: Vec<&str> = after.split("\n      - ").skip(1).collect();
    let [page, otherwise, kept, answers, ended] = steps[..] else {
        panic!("the page, the comparison and what is kept: {steps:?}")
    };
    assert!(page.contains("if: always()") && page.contains("tools/walk/page.mjs"), "{page}");
    assert!(page.contains(">> \"$GITHUB_STEP_SUMMARY\""), "{page}");
    // Compared before `walk` is kept, which holds what was found, and never what makes the job red.
    let compares = "run: node tools/walk/otherwise.mjs \"$KEPT\" >> \"$GITHUB_STEP_SUMMARY\"";
    for part in ["if: always()", "continue-on-error: true", "timeout-minutes: 2", compares] {
        assert!(otherwise.contains(part), "{part}: {otherwise}");
    }
    assert!(kept.contains("if: always()") && kept.contains("retention-days: 14"), "{kept}");
    let folders: Vec<&str> = kept
        .lines()
        .filter_map(|line| line.trim().strip_prefix("${{ steps.walked.outputs.kept }}/"))
        .collect();
    assert_eq!(folders, ["steps.txt", "said", "norm", "shots", "stack", "otherwise.txt"]);
    // What the next walks are compared with, also when a step failed.
    let norm_alone = "if: always()\n        with:\n          name: walk-answers\n          path: ${{ steps.walked.outputs.kept }}/norm\n          retention-days: 14\n";
    assert!(answers.contains(norm_alone), "{answers}");
    // What a release reads of a walk that passed (`tools/lib/release-walk.sh`), kept as long as the rest and nothing more.
    let steps_alone = "name: walk-steps\n          path: ${{ steps.walked.outputs.kept }}/steps.txt\n          retention-days: 14\n";
    assert!(ended.contains(steps_alone), "{ended}");
}

/// Runs the walk's own step of the action, with a `sudo` that hands on what it is told to and nothing else, and a walk
/// that says which areas it was given and ends with `code`: the step's code, its log, what it kept and its outputs.
fn walk(name: &str, log: &str, code: i32) -> (Option<i32>, String, String, String) {
    let dir = std::env::temp_dir().join(format!("xtask-walk-step-{}-{name}", std::process::id()));
    std::fs::create_dir_all(dir.join("tools")).unwrap();
    let sudo = r#"#!/usr/bin/env bash
names=${1#--preserve-env=}; shift
kept=("PATH=$PATH"); for name in ${names//,/ }; do kept+=("$name=${!name}"); done
exec env -i "${kept[@]}" "$@"
"#;
    write_program(&dir.join("sudo"), sudo);
    let said =
        format!("#!/bin/sh\necho \"heard: $1 of $WALK_ONLY\"\necho 'heard: a warning' >&2\nexit {code}\n");
    write_program(&dir.join("tools/walk.sh"), &said);
    let step =
        steps_of(WALK).into_iter().filter_map(|step| step.run).find(|run| run.contains("tools/walk.sh"));
    let out = program("bash")
        .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", &step.unwrap()])
        .current_dir(&dir)
        .env("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()))
        .env("GITHUB_OUTPUT", dir.join("outputs"))
        .envs([("MODE", "steps"), ("WALK_ONLY", "shop env"), ("LOG", log)])
        .output()
        .unwrap();
    let printed = [out.stdout, out.stderr].concat();
    let kept = std::fs::read_to_string(dir.join("target/walk/walk.log")).unwrap();
    let outputs = std::fs::read_to_string(dir.join("outputs")).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    (out.status.code(), String::from_utf8(printed).unwrap(), kept, outputs)
}

const HEARD: &str = "heard: steps of shop env\nheard: a warning\n";

/// A step about access may say what it heard, and a job's log is anybody's to read.
#[test]
fn a_walk_told_to_keep_quiet_prints_nothing_and_keeps_what_it_said() {
    for code in [0, 1] {
        let (ended, log, kept, _) = walk(&format!("quiet-{code}"), "false", code);
        assert_eq!((ended, log.as_str(), kept.as_str()), (Some(code), "", HEARD));
    }
}

#[test]
fn a_walk_says_what_it_does_and_how_it_ended() {
    for (code, how) in [(0, "passed"), (1, "failed"), (2, "not-started"), (137, "stopped")] {
        let (ended, log, kept, outputs) = walk(&format!("loud-{code}"), "true", code);
        assert_eq!((ended, log.as_str(), kept.as_str()), (Some(code), HEARD, HEARD));
        assert_eq!(outputs.lines().last(), Some(format!("ended={how}").as_str()));
    }
}

/// What may be shown of a walk is for the job that uses the action to say.
#[test]
fn the_walks_action_publishes_nothing_itself() {
    assert!(!WALK.contains("GITHUB_STEP_SUMMARY") && !WALK.contains("upload-artifact"));
}
