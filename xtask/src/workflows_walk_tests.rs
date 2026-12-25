//! What decision 0270 holds of the walk of a pull request: what a stranger's code is given, what is never shown, the name
//! the factory knows the check by, and, by running the workflow's own steps, what is compared and what is answered.

use std::path::Path;

use super::jobs::{JobStep, jobs};
use super::triggers::events;
use crate::changelog::repo::Repo;
use crate::scan::strip_hash_comments;
use crate::test_programs::program;

const WALK: &str = include_str!("../../.github/workflows/walk.yml");

fn steps(text: &str) -> Vec<JobStep> {
    jobs(text).into_iter().flat_map(|job| job.steps).collect()
}

fn with<'a>(step: &'a JobStep, name: &str) -> Option<&'a str> {
    step.with.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str())
}

/// Which rules `text` breaks.
fn broken(text: &str) -> Vec<&'static str> {
    let text = &strip_hash_comments(text);
    let mut started_by: Vec<String> = events(text).into_iter().map(|(_, event)| event).collect();
    started_by.sort();
    // Up to the next key of the workflow, so that one more is seen.
    let may = "\npermissions:\n  contents: read\n  actions: read\nconcurrency:\n";
    let said: String =
        text.lines().filter(|line| !line.trim().is_empty()).map(|line| format!("{line}\n")).collect();
    let steps = steps(text);
    let uses = |name: &str| -> Vec<&JobStep> {
        steps.iter().filter(|step| step.uses.as_deref().is_some_and(|uses| uses.starts_with(name))).collect()
    };
    let (walks, kept) = (uses("./.github/actions/walk"), uses("actions/upload-artifact@"));
    let tokens = steps.iter().filter(|step| step.env.iter().any(|(_, value)| value.contains("github.token")));
    [
        ("events", started_by == ["pull_request", "workflow_dispatch"]),
        ("secrets", !text.contains("secrets")),
        ("permissions", said.contains(may) && text.matches("permissions:").count() == 1),
        ("cache", !text.contains("actions/cache@") && !text.contains("actions/cache/save@")),
        ("token", tokens.count() == 1 && text.matches("github.token").count() == 1),
        (
            "name",
            jobs(text).iter().map(|job| job.name.as_str()).eq(["walk"]) && !text.contains("\n    name:"),
        ),
        ("log", walks.len() == 1 && walks.iter().all(|step| with(step, "log") == Some("false"))),
        (
            "shown",
            // The action says where the folder is, too.
            !["walk.log", "outputs.kept"].iter().any(|kept| text.contains(kept))
                && text.matches("target/walk").count() == 1,
        ),
        (
            "kept",
            kept.len() == 1
                && kept.iter().all(|step| {
                    with(step, "path") == Some("walk.json") && with(step, "retention-days") == Some("14")
                }),
        ),
    ]
    .into_iter()
    .filter_map(|(rule, holds)| (!holds).then_some(rule))
    .collect()
}

#[test]
fn a_strangers_walk_reads_and_shows_no_more_than_it_may() {
    assert_eq!(broken(WALK), Vec::<&str>::new());
    for (rule, from, to) in [
        ("events", "  pull_request:\n", "  pull_request_target:\n"),
        ("secrets", "BASE: ${{ inputs.base }}", "BASE: ${{ secrets.BASE }}"),
        ("permissions", "  actions: read\n", "  actions: write\n"),
        ("permissions", "  actions: read\n", "  actions: read\n  issues: write\n"),
        ("permissions", "    timeout-minutes: 60\n", "    timeout-minutes: 60\n    permissions: write-all\n"),
        ("cache", "actions/cache/restore@", "actions/cache@"),
        ("token", "BASE: ${{ inputs.base }}", "BASE: ${{ github.token }}"),
        // The factory's scripts leave out the check of exactly that name.
        ("name", "\n  walk:\n", "\n  walks:\n"),
        ("name", "    timeout-minutes: 60\n", "    timeout-minutes: 60\n    name: The walk\n"),
        ("log", "          log: \"false\"\n", ""),
        ("log", "log: \"false\"", "log: \"true\""),
        ("shown", "part target/walk walk.json", "part target/walk walk.json; cat target/walk/said/*"),
        (
            "shown",
            "part target/walk walk.json",
            "part x walk.json; cat ${{ steps.walked.outputs.kept }}/said/*",
        ),
        ("kept", "path: walk.json", "path: target/walk"),
        ("kept", "retention-days: 14", "retention-days: 90"),
    ] {
        let text = WALK.replacen(from, to, 1);
        assert!(text != WALK && broken(&text).contains(&rule), "{rule}: {from:?} as {to:?}");
    }
}

#[test]
fn a_draft_starts_nothing_and_a_newer_push_ends_only_its_own_pull_requests_walk() {
    assert!(WALK.contains("\n    types: [opened, reopened, ready_for_review, synchronize]\n"));
    assert!(WALK.contains("\n    if: ${{ !github.event.pull_request.draft }}\n"));
    // Started by hand there is no number, and the run's own id is no other's group.
    let group =
        "group: walk-${{ github.event.pull_request.number || github.run_id }}\n  cancel-in-progress: true\n";
    assert!(WALK.contains(group));
}

/// Runs the script of the step called `name` in `dir`: its code, what it printed and what it put on the run's page.
fn run(name: &str, dir: &Path, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let named = WALK.split_once(&format!("- name: {name}\n")).expect(name).0.lines().count();
    let step = steps(WALK).into_iter().find(|step| step.line == named).expect(name);
    let page = dir.join("page");
    let out = program("bash")
        .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", &step.run.expect(name)])
        .current_dir(dir)
        .envs([("GITHUB_STEP_SUMMARY", &page), ("GITHUB_ENV", &dir.join("env"))])
        .envs([("RUNNER_TEMP", dir)])
        .env("GITHUB_ACTIONS", "true")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    let said = String::from_utf8([out.stdout, out.stderr].concat()).unwrap();
    (out.status.code(), said, std::fs::read_to_string(page).unwrap_or_default())
}

/// The checkout is GitHub's merge, made when `main` had moved on: what `main` got is not the pull request's to walk.
#[test]
fn only_the_pull_requests_own_change_is_compared() {
    let repo = Repo::new("walk-base");
    repo.write("rust-toolchain.toml", "channel = \"1.2.3\"\n");
    repo.commit("A toolchain");
    repo.branch("theirs", "main", &["Theirs"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.write("moved-on", "main");
    repo.commit("Main moves on");
    let base = repo.git(&["rev-parse", "HEAD"]);
    repo.git(&["checkout", "-q", "-b", "merged"]);
    repo.merge("merged", 7, "theirs");

    let clone = repo.shallow("merged", "2");
    let changed = |env: &[(&str, &str)]| {
        let (code, said, _) = run("What it is compared with, as origin/main", &clone.dir, env);
        assert_eq!(code, Some(0), "{said}");
        clone.git(&["diff", "--name-only", "origin/main", "HEAD"])
    };
    assert_eq!(changed(&[("BASE", "")]), "specs/features/theirs.feature");
    assert_eq!(clone.git(&["rev-parse", "origin/main"]), base);
    // By hand, whatever is named.
    let first = repo.git(&["rev-parse", "v0.1.0"]);
    assert_eq!(changed(&[("BASE", &first)]), "moved-on\nrust-toolchain.toml\nspecs/features/theirs.feature");
    assert!(std::fs::read_to_string(clone.dir.join("env")).unwrap().contains("TOOLCHAIN=1.2.3-x86_64"));
}

/// The answer of a walk of one area whose one step ended as `how`, when main's newest walk kept `main`.
fn answer(name: &str, how: &str, main: &str, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let dir = std::env::temp_dir().join(format!("xtask-walk-answer-{}-{name}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools");
    std::os::unix::fs::symlink(tools, dir.join("tools")).unwrap();
    std::fs::write(dir.join("main-steps.txt"), main).unwrap();
    if how != "none" {
        let step = format!(r#"{{"how": "{how}", "what": "a shop sells", "took": 1, "why": "it did not"}}"#);
        let walked =
            format!(r#"{{"started": true, "areas": [{{"area": "shop", "took": 1, "steps": [{step}]}}]}}"#);
        std::fs::write(dir.join("walk.json"), walked).unwrap();
    }
    let reached = [("REACHED", "success"), ("AREAS", "shop"), ("ENDED", "failed")];
    let ran = run("The answer", &dir, &[&reached[..], env].concat());
    std::fs::remove_dir_all(&dir).unwrap();
    ran
}

#[test]
fn the_check_is_red_for_what_is_held_against_the_change_and_for_no_answer() {
    const MAIN: &str = "FAIL     shop       a shop sells: it did not  1 s\n";
    for (name, how, main, env, code, says) in [
        ("ok", "ok", "", &[("ENDED", "passed")][..], 0, "1 steps in 1 area: 1 ok, 0 FAIL"),
        ("fails", "FAIL", "", &[], 1, "No walk of main to compare with"),
        ("on-main", "FAIL", MAIN, &[], 0, "Also fails on main, and is not held against the change"),
        ("killed", "ok", "", &[("ENDED", "stopped")], 2, "The walk was stopped before it ended"),
        // Another area, that it did not come to, would else read as one that passed.
        ("killed-red", "FAIL", "", &[("ENDED", "stopped")], 2, "The walk was stopped before it ended"),
        ("no-build", "none", "", &[("ENDED", "not-started")], 2, "is missing or cannot be read"),
        ("nothing", "none", "", &[("AREAS", "")], 0, "Nothing to walk"),
        ("no-areas", "none", "", &[("REACHED", "failure"), ("AREAS", "")], 2, "The walk could not start"),
    ] {
        let (ended, said, page) = answer(name, how, main, env);
        assert_eq!(ended, Some(code), "{name}: {said}");
        assert!(page.contains(says), "{name}: {page}");
        // GitHub makes the annotations of these lines, and an agent reads those alone.
        // It keeps ten errors a step, which failed steps may use up, so that a walk was stopped is a warning.
        let told = match code {
            0 => "::notice title=",
            _ if name.starts_with("killed") => "::warning title=The walk was stopped::",
            _ => "::error title=",
        };
        assert!(said.lines().any(|line| line.starts_with(told)), "{name}: {said}");
        assert!(
            !page.contains("\n::") && page.starts_with("```text\n") && page.ends_with("\n```\n"),
            "{name}: {page}"
        );
    }
}

/// GitHub may not answer, and there may be no such walk: then nothing is compared, and the walk goes on.
#[test]
fn a_walk_of_main_that_cannot_be_had_stops_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("xtask-walk-main-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("tools/lib")).unwrap();
    let write = |file: &str, text: &str| {
        std::fs::write(dir.join(file), format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(dir.join(file), std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    write("unzip", "[ \"$1 $3\" = \"-p steps.txt\" ] && cat \"$2\"");
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    for (found, gh, kept) in [
        ("echo 17", "echo \"ok $2\"", Some("ok repos/Weftsh/weft/actions/artifacts/17/zip\n")),
        ("echo 17", "echo half; exit 1", None),
        ("true", "echo asked for nothing", None),
        ("exit 1", "exit 1", None),
    ] {
        write("tools/lib/main-runs.sh", found);
        write("gh", gh);
        let env = [("PATH", path.as_str()), ("GITHUB_REPOSITORY", "Weftsh/weft")];
        let (code, said, _) = run("The newest night's walk of main", &dir, &env);
        assert_eq!(code, Some(0), "{said}");
        assert_eq!(
            std::fs::read_to_string(dir.join("main-steps.txt")).ok().as_deref(),
            kept,
            "{found}: {said}"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
