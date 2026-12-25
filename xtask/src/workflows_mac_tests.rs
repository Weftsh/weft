//! A release while its Mac build is not there yet (decision 0216): which release `pack` has install.sh give a Mac
//! instead, and what `mac-report` says of a build that did not come. Both are release.yml's own steps, run with a `gh`
//! that answers from a file, through jq as GitHub's does.

use crate::test_programs::program;
use std::os::unix::fs::PermissionsExt;

use super::super::{Job, jobs};

const RELEASE: &str = include_str!("../../.github/workflows/release.yml");

const GH: &str = r#"#!/usr/bin/env bash
printf '%s\n' "$*" >> asked
answer=answer filter=.
while [ $# -gt 0 ]; do
  case "$1" in
    --jq) filter="$2" ;;
    -X) answer=written ;;
  esac
  shift
done
[ -e "$answer" ] || { echo 'gh: Bad gateway (HTTP 502)' >&2; exit 1; }
jq -r "$filter" "$answer"
"#;

fn job<'a>(jobs: &'a [Job], name: &str) -> &'a Job {
    jobs.iter().find(|job| job.name == name).unwrap()
}

/// What a step did: whether it went well, what it asked GitHub, and what it handed on.
struct Ran {
    ok: bool,
    asked: String,
    outputs: String,
}

/// A new folder for one run of a step of the job `of`: numbered, as `cargo test` runs every test in one process.
fn folder(name: &str, of: &str) -> std::path::PathBuf {
    static FOLDERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let at = FOLDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("xtask-mac-{}-{at}-{of}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn two_runs_of_the_same_step_and_case_never_share_a_folder() {
    let (one, other) = (folder("twice", "pack"), folder("twice", "pack"));
    assert_ne!(one, other, "under `cargo test` one would remove it while the other reads it");
    for dir in [one, other] {
        std::fs::remove_dir(dir).unwrap();
    }
}

/// Runs the step of the job `of` that asks GitHub, which answers `answer`, or nothing at all.
fn run(name: &str, of: &str, answer: Option<&str>, env: &[(&str, &str)]) -> Ran {
    let jobs = jobs(RELEASE);
    let asks = |run: &&str| run.contains("gh api");
    let step = job(&jobs, of).steps.iter().filter_map(|step| step.run.as_deref()).find(asks).unwrap();
    let dir = folder(name, of);
    std::fs::write(dir.join("gh"), GH).unwrap();
    std::fs::set_permissions(dir.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("written"), r#"{"html_url": "https://github.com/Weftsh/weft/issues/9"}"#)
        .unwrap();
    if let Some(answer) = answer {
        std::fs::write(dir.join("answer"), answer).unwrap();
    }
    let out = program("bash")
        .args(["-eo", "pipefail", "-c", step])
        .current_dir(&dir)
        .env("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap()))
        .env("VERSION", "0.1.16")
        .env("GITHUB_REPOSITORY", "Weftsh/weft")
        .env("GITHUB_SERVER_URL", "https://github.com")
        .env("GITHUB_RUN_ID", "77")
        .env("GITHUB_RUN_ATTEMPT", "2")
        .env("GITHUB_OUTPUT", dir.join("outputs"))
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    let ran = Ran { ok: out.status.success(), asked: read("asked"), outputs: read("outputs") };
    std::fs::remove_dir_all(&dir).unwrap();
    ran
}

/// A release as GitHub's API gives one, with `files` of the Mac's three, all uploaded.
fn release(version: &str, draft: bool, prerelease: bool, files: usize) -> serde_json::Value {
    let archive = format!("weft-cli-{version}-aarch64-apple-darwin.tar.gz");
    let assets: Vec<_> = ["install.sh", "SHA256SUMS.macos", "SHA256SUMS.macos.sig", &archive]
        .iter()
        .take(files + 1)
        .map(|name| serde_json::json!({ "name": name, "state": "uploaded" }))
        .collect();
    serde_json::json!({
        "tag_name": format!("v{version}"), "draft": draft, "prerelease": prerelease, "assets": assets,
    })
}

fn chosen(name: &str, version: &str, releases: &[serde_json::Value]) -> String {
    let answer = serde_json::Value::from(releases.to_vec()).to_string();
    let ran = run(name, "pack", Some(&answer), &[("VERSION", version)]);
    assert!(ran.ok, "{name}");
    ran.outputs.trim().strip_prefix("before=").unwrap().to_owned()
}

#[test]
fn a_mac_is_given_the_highest_release_below_this_one_that_has_all_its_mac_files() {
    let mut half = release("0.1.11", false, false, 3);
    half["assets"][3]["state"] = "starter".into();
    let mut other = release("0.0.1", false, false, 3);
    other["tag_name"] = "warm-dependencies".into();
    // In the order they were made, which is not that of their versions.
    let releases = [
        other,
        release("0.1.9", false, false, 3),
        release("0.2.0", false, false, 3),
        release("0.1.15", false, false, 0),
        release("0.1.14", false, false, 2),
        release("0.1.13", true, false, 3),
        release("0.1.12", false, true, 3),
        half,
        release("0.1.10", false, false, 3),
        release("0.1.16-rc.1", false, false, 3),
    ];
    assert_eq!(chosen("highest", "0.1.16", &releases), "0.1.10", "not 0.1.9, which only reads as higher");
    assert_eq!(chosen("candidate", "0.2.0-rc.1", &releases), "0.1.10", "0.2.0 comes after its candidate");
    assert_eq!(chosen("later", "0.2.1", &releases), "0.2.0");
    assert_eq!(chosen("lowest", "0.1.9", &releases), "", "none is below it, and the release goes on");
    assert_eq!(chosen("first", "0.1.16", &[]), "");
}

#[test]
fn a_release_stops_before_it_is_out_when_github_does_not_say_what_came_before() {
    let ran = run("pack-down", "pack", None, &[]);
    assert!(!ran.ok && ran.outputs.is_empty(), "{}", ran.outputs);
    let jobs = jobs(RELEASE);
    let pack = job(&jobs, "pack");
    assert!(!pack.body.contains("permissions:") && !pack.body.contains("secrets."), "it reads, no more");
}

const REPORTED: &str = r#"[
  {"number": 4, "title": "The Mac build of v0.1.15 is not out"},
  {"number": 5, "title": "The Mac build of v0.1.16 is not out", "pull_request": {}},
  {"number": 6, "title": "The Mac build of v0.1.16 is not out"}
]"#;
const NOT_REPORTED: &str = r#"[{"number": 4, "title": "The Mac build of v0.1.15 is not out"}]"#;

fn report(name: &str, issues: Option<&str>, built: &str, added: &str) -> Ran {
    run(name, "mac-report", issues, &[("BUILT", built), ("ADDED", added)])
}

#[test]
fn a_mac_build_that_did_not_come_opens_one_issue_and_the_next_attempt_adds_to_it() {
    let first = report("first", Some(NOT_REPORTED), "cancelled", "skipped");
    assert!(first.ok, "{}", first.asked);
    for says in [
        "-X POST repos/Weftsh/weft/issues -f title=The Mac build of v0.1.16 is not out -f body=",
        "labels[]=needs-lundin",
        "https://github.com/Weftsh/weft/actions/runs/77",
        "- `build-macos`: cancelled\n- `publish-macos`: skipped\n",
        "`gh api -X POST repos/Weftsh/weft/actions/runs/77/rerun-failed-jobs`",
    ] {
        assert!(first.asked.contains(says), "{says}: {}", first.asked);
    }

    let second = report("second", Some(REPORTED), "success", "failure");
    assert!(
        second.ok && second.asked.contains("-X POST repos/Weftsh/weft/issues/6/comments"),
        "{}",
        second.asked
    );
    assert!(
        second.asked.contains("- `build-macos`: success\n- `publish-macos`: failure\n"),
        "{}",
        second.asked
    );
    assert!(!second.asked.contains("title=") && !second.asked.contains("state=closed"), "{}", second.asked);
}

#[test]
fn the_attempt_that_adds_the_mac_files_closes_the_issue_and_one_that_did_at_once_says_nothing() {
    let later = report("later", Some(REPORTED), "success", "success");
    let (_, wrote) = later.asked.split_once("-X POST repos/Weftsh/weft/issues/6/comments").unwrap();
    assert!(later.ok && wrote.contains("The Mac files of v0.1.16 are on the release now"), "{wrote}");
    assert!(wrote.contains("-X PATCH repos/Weftsh/weft/issues/6 -f state=closed"), "{wrote}");

    let at_once = report("at-once", Some(NOT_REPORTED), "success", "success");
    assert!(at_once.ok && !at_once.asked.contains("-X "), "{}", at_once.asked);
}

#[test]
fn a_report_that_github_does_not_answer_is_red_and_opens_nothing() {
    for added in ["skipped", "success"] {
        let ran = report(&format!("down-{added}"), None, "cancelled", added);
        assert!(!ran.ok && !ran.asked.contains("-X "), "{}", ran.asked);
    }
}

#[test]
fn the_report_runs_after_every_real_release_and_nothing_waits_for_it() {
    let jobs = jobs(RELEASE);
    let report = job(&jobs, "mac-report");
    assert_eq!(report.needs, ["publish", "build-macos", "publish-macos"]);
    assert_eq!(
        report.if_condition.as_deref(),
        Some("always() && !inputs.rehearse && needs.publish.result == 'success'")
    );
    assert!(report.steps.iter().all(|step| step.uses.is_none()), "it checks nothing out");
    assert!(!report.body.contains("secrets."));
    assert!(jobs.iter().all(|job| !job.needs.iter().any(|needed| needed == "mac-report")));
}
