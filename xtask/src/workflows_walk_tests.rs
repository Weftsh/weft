//! What decision 0270 holds of the walk of a pull request: what a stranger's code is given, what is never shown, the name
//! the factory knows the check by, and, by running the workflow's own steps, what is compared and what is answered.

use std::path::Path;

use super::jobs::{JobStep, jobs, steps_of};
use super::triggers::events;
use crate::changelog::repo::Repo;
use crate::scan::strip_hash_comments;
use crate::test_programs::program;

const WALK: &str = include_str!("../../.github/workflows/walk.yml");

/// The factory's scripts leave out the checks of exactly these names, a runner's with its number after it.
const JOBS: [&str; 3] = ["walk-build", "walk-runner", "walk"];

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
    let may = "\npermissions:\n  contents: read\n  actions: read\n  pull-requests: read\nconcurrency:\n";
    let said: String =
        text.lines().filter(|line| !line.trim().is_empty()).map(|line| format!("{line}\n")).collect();
    let steps = steps(text);
    let uses = |name: &str| -> Vec<&JobStep> {
        steps.iter().filter(|step| step.uses.as_deref().is_some_and(|uses| uses.starts_with(name))).collect()
    };
    // The one that builds walks nothing, and prints what a compiler says.
    let mut walks = uses("./.github/actions/walk");
    walks.retain(|step| with(step, "only") != Some("build"));
    // Each artifact there is, with its file and the days it is kept.
    let kept: Vec<_> = uses("actions/upload-artifact@")
        .iter()
        .map(|step| ["name", "path", "retention-days"].map(|key| with(step, key).unwrap_or_default()))
        .collect();
    let tokens = steps.iter().filter(|step| step.env.iter().any(|(_, value)| value.contains("github.token")));
    [
        ("events", started_by == ["pull_request", "workflow_dispatch"]),
        ("secrets", !text.contains("secrets")),
        ("permissions", said.contains(may) && text.matches("permissions:").count() == 1),
        ("cache", !text.contains("actions/cache@") && !text.contains("actions/cache/save@")),
        ("token", tokens.count() == 2 && text.matches("github.token").count() == 2),
        ("name", jobs(text).iter().map(|job| job.name.as_str()).eq(JOBS) && !text.contains("\n    name:")),
        ("log", walks.len() == 1 && walks.iter().all(|step| with(step, "log") == Some("false"))),
        (
            "shown",
            // The action says where the folder is, too.
            !["walk.log", "outputs.kept"].iter().any(|kept| text.contains(kept))
                && text.matches("target/walk").count() == 1,
        ),
        (
            "kept",
            kept == [
                ["walk-answer-main", "${{ runner.temp }}/main-steps.txt", "1"],
                ["walk-programs", "${{ runner.temp }}/walk-programs/programs.tgz", "1"],
                ["walk-answer-${{ matrix.runner }}", "walk.json", "14"],
            ],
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
        ("name", "\n  walk-build:\n", "\n  build:\n"),
        ("permissions", "    timeout-minutes: 60\n", "    timeout-minutes: 60\n    permissions: write-all\n"),
        ("cache", "actions/cache/restore@", "actions/cache@"),
        ("token", "BASE: ${{ inputs.base }}", "BASE: ${{ github.token }}"),
        ("name", "\n  walk:\n", "\n  walks:\n"),
        ("name", "    timeout-minutes: 60\n", "    timeout-minutes: 60\n    name: The walk\n"),
        ("log", "          log: \"false\"\n", ""),
        ("log", "log: \"false\"", "log: \"true\""),
        ("shown", "target/walk walk.json", "target/walk walk.json; cat target/walk/said/*"),
        ("shown", "target/walk walk.json", "x walk.json; cat ${{ steps.walked.outputs.kept }}/said/*"),
        ("kept", "path: walk.json", "path: target/walk"),
        ("kept", "retention-days: 14", "retention-days: 90"),
        ("kept", "name: walk-programs\n          path: ${{", "name: programs\n          path: ${{"),
        ("kept", "programs.tgz\n          retention-days: 1\n", "programs.tgz\n"),
    ] {
        let text = WALK.replacen(from, to, 1);
        assert!(text != WALK && broken(&text).contains(&rule), "{rule}: {from:?} as {to:?}");
    }
}

#[test]
fn a_draft_that_changes_no_area_walks_nothing_and_a_run_ends_only_its_own_commits_walk() {
    assert!(WALK.contains("\n    types: [opened, reopened, ready_for_review, synchronize]\n"));
    // Without an area nobody walks.
    assert!(WALK.contains("\n    needs: walk-build\n    if: needs.walk-build.outputs.areas != ''\n"));
    // The one that adds up goes on after a runner that died, but not after a newer run nor for such a draft.
    let adds_up = "\n    if: ${{ always() && !cancelled() && (needs.walk-build.outputs.draft != 'true' || \
                   needs.walk-build.outputs.areas != '') }}\n";
    assert!(WALK.contains(&format!("\n    needs: [{}]{adds_up}", JOBS[..2].join(", "))));
    // Started by hand there is no number, and the run's own id is no other's group.
    let group = "group: walk-${{ github.event.pull_request.number || github.run_id }}-${{ \
                 github.event.pull_request.head.sha }}\n  cancel-in-progress: true\n";
    assert!(WALK.contains(group));
}

/// Runs the script of the step called `name` in `dir`: its code, what it printed and what it put on the run's page.
fn run(name: &str, dir: &Path, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    run_of(WALK, &steps(WALK), name, dir, env)
}

fn run_of(
    text: &str,
    steps: &[JobStep],
    name: &str,
    dir: &Path,
    env: &[(&str, &str)],
) -> (Option<i32>, String, String) {
    let named = text.split_once(&format!("- name: {name}\n")).expect(name).0.lines().count();
    let step = steps.iter().find(|step| step.line == named).expect(name);
    let page = dir.join("page");
    let out = program("bash")
        .args(["--noprofile", "--norc", "-eo", "pipefail", "-c", step.run.as_deref().expect(name)])
        .current_dir(dir)
        .envs([("GITHUB_STEP_SUMMARY", &page), ("GITHUB_ENV", &dir.join("env"))])
        .envs([("RUNNER_TEMP", dir), ("GITHUB_OUTPUT", &dir.join("out"))])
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

/// Out of draft it is all that the change reaches, which `tools/walk.sh` says.
#[test]
fn a_draft_is_walked_in_the_areas_whose_own_files_it_changes() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new("walk-draft");
    repo.write("tools/walk/areas/shop.mjs", "");
    repo.write("tools/walk/areas/gone.mjs", "// Core: it is\n");
    repo.write("tools/walk.sh", "#!/bin/sh\n[ \"$*\" = \"changed --list\" ] && printf 'all\\nreached\\n'\n");
    std::fs::set_permissions(repo.dir.join("tools/walk.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    repo.commit("Areas");
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let own = "The areas whose own files a draft changes";
    assert!(
        WALK.contains(&format!("{own}\n        id: draft\n        if: steps.now.outputs.draft == 'true'\n"))
    );
    let areas = |step: &str, env: &[(&str, &str)]| {
        let (code, said, _) = run(step, &repo.dir, env);
        assert_eq!(code, Some(0), "{said}");
        let told = std::fs::read_to_string(repo.dir.join("out")).unwrap();
        told.lines().last().unwrap().replacen("areas=", "", 1)
    };
    let all = "Which areas the change reaches";
    let reached = |draft: &str| areas(all, &[("DRAFT", draft), ("OWN", &areas(own, &[]))]);
    // What reaches areas, and is no file of one that is there.
    for file in ["tools/walk/lib.mjs", "tools/walk/recorded/shop.txt", "tools/walk/areas/deeper/env.mjs"] {
        repo.write(file, "changed");
    }
    repo.git(&["rm", "-q", "tools/walk/areas/gone.mjs"]);
    repo.commit("No area");
    assert_eq!(reached("true"), "");
    repo.write("tools/walk/areas/shop.mjs", "changed");
    repo.write("tools/walk/areas/newest.mjs", "new");
    repo.commit("Two areas");
    // Started by hand, nothing says of a draft.
    assert_eq!(["true", "false", ""].map(reached), ["newest shop", "all reached", "all reached"]);
}

/// The answer of a walk of one area whose one step ended as `how`, when main's newest walk kept `main`.
fn answer(name: &str, how: &str, main: &str, env: &[(&str, &str)]) -> (Option<i32>, String, String) {
    let dir = std::env::temp_dir().join(format!("xtask-walk-answer-{}-{name}", std::process::id()));
    drop(std::fs::remove_dir_all(&dir));
    std::fs::create_dir_all(&dir).unwrap();
    std::os::unix::fs::symlink(crate::own_tree::file("tools"), dir.join("tools")).unwrap();
    std::fs::create_dir_all(dir.join("answers/walk-answer-main")).unwrap();
    std::fs::create_dir_all(dir.join("answers/walk-answer-1")).unwrap();
    std::fs::write(dir.join("answers/walk-answer-main/main-steps.txt"), main).unwrap();
    if how != "none" {
        let step = format!(r#"{{"how": "{how}", "what": "a shop sells", "took": 1, "why": "it did not"}}"#);
        let walked = format!(
            r#"{{"started": true, "stopped": {}, "areas": [{{"area": "shop", "took": 1, "steps": [{step}]}}]}}"#,
            name.starts_with("killed")
        );
        std::fs::write(dir.join("answers/walk-answer-1/walk.json"), walked).unwrap();
    }
    let reached = [("REACHED", "success"), ("AREAS", "shop"), ("BUILT", "success")];
    let ran = run("The answer", &dir, &[&reached[..], env].concat());
    std::fs::remove_dir_all(&dir).unwrap();
    ran
}

#[test]
fn the_check_is_red_for_what_is_held_against_the_change_and_for_no_answer() {
    const MAIN: &str = "FAIL     shop       a shop sells: it did not  1 s\n";
    for (name, how, main, env, code, says) in [
        ("ok", "ok", "", &[][..], 0, "1 steps in 1 area: 1 ok, 0 FAIL"),
        ("fails", "FAIL", "", &[], 1, "No walk of main to compare with"),
        ("on-main", "FAIL", MAIN, &[], 0, "Also fails on main, and is not held against the change"),
        ("killed", "ok", "", &[], 2, "was stopped before it ended"),
        // A runner that died left no file, and what it had to walk would else read as one that passed.
        ("died", "ok", "", &[("AREAS", "shop env")], 2, "not walked: env"),
        ("all-died", "none", "", &[], 2, "not walked: shop"),
        ("no-build", "none", "", &[("BUILT", "failure")], 2, "Not walked: shop."),
        ("nothing", "none", "", &[("AREAS", ""), ("BUILT", "skipped")], 0, "Nothing to walk"),
        // Its runner died, and nothing is known of it.
        ("no-word", "none", "", &[("REACHED", ""), ("AREAS", ""), ("BUILT", "failure")], 2, "is not known"),
        (
            "no-areas",
            "none",
            "",
            &[("REACHED", "failure"), ("AREAS", ""), ("BUILT", "failure")],
            2,
            "The walk could not start",
        ),
    ] {
        let (ended, said, page) = answer(name, how, main, env);
        assert_eq!(ended, Some(code), "{name}: {said}");
        assert!(page.contains(says), "{name}: {page}");
        // GitHub makes the annotations of these lines, and an agent reads those alone.
        let told = if code == 0 { "::notice title=" } else { "::error title=" };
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

/// A stranger's programs are for the walk of their own pull request, and for no other workflow to start.
#[test]
fn no_other_workflow_reads_what_was_built_to_be_walked() {
    let own = crate::own_tree::file(".github/workflows");
    for file in std::fs::read_dir(own).unwrap().map(|file| file.unwrap().path()) {
        let reads = std::fs::read_to_string(&file).unwrap().contains("walk-programs");
        assert_eq!(reads, file.ends_with("walk.yml"), "{}", file.display());
    }
}

/// Decision 0270 went on saying "the one artifact" when there were three: whoever adds a job or an artifact goes by it.
#[test]
fn the_decision_names_every_job_and_all_that_is_handed_on() {
    let decision = include_str!("../../docs/decisions/0526-the-walk-of-a-pull-request-is-spread.md");
    let kept = WALK
        .lines()
        .filter_map(|line| line.trim().strip_prefix("name: walk-"))
        .map(|name| format!("walk-{}", name.replace("${{ matrix.runner }}", "<n>")));
    let jobs = JOBS.map(str::to_owned);
    for name in kept.chain(jobs) {
        assert!(
            decision.contains(&format!("`{name}`")) || decision.contains(&format!("`{name} (<n>)`")),
            "{name}"
        );
    }
}

/// An older commit, started by hand, has no such scripts: they are of the ref the walk was started from.
#[test]
fn the_areas_are_handed_to_runners_by_the_number() {
    let repo = Repo::new("walk-spread");
    repo.write("tools/walk/spread.mjs", include_str!("../../tools/walk/spread.mjs"));
    repo.write("tools/lib/main-runs.sh", "echo\n");
    repo.write(".github/actions/walk/action.yml", ACTION);
    repo.commit("The spread");
    let clone = repo.shallow("main", "2");
    let sha = clone.git(&["rev-parse", "HEAD"]);
    clone.git(&["checkout", "-q", "HEAD^"]);
    assert!(!clone.dir.join("tools/walk/spread.mjs").exists());
    std::fs::write(clone.dir.join("main-steps.txt"), "ok  shop  it sells  90.0 s\nok  env  it is set  5 s\n")
        .unwrap();
    let env = [("AREAS", "env shop"), ("MOST", "4"), ("GITHUB_SHA", sha.as_str())];
    // One from before `verdict.mjs` never wrote down that an area ended: each would be held against the change.
    let scripts = "The scripts that spread and build them";
    let (code, said, _) = run(scripts, &clone.dir, &env);
    assert_eq!(code, Some(1), "{said}");
    assert!(said.contains("::error title=The walk could not start::This commit is older than"), "{said}");
    clone.write("tools/walk/verdict.mjs", "");
    for step in [scripts, "Which runner walks which"] {
        let (code, said, _) = run(step, &clone.dir, &env);
        assert_eq!(code, Some(0), "{said}");
    }
    let handed = std::fs::read_to_string(clone.dir.join("out")).unwrap();
    assert_eq!(handed, "spread=[\"shop\",\"env\"]\nrunners=[1,2]\n");
}

const ACTION: &str = include_str!("../../.github/actions/walk/action.yml");

/// What one job packs another takes: all a walk starts from, and none of the keys the made-up releases were signed with.
#[test]
fn a_runner_walks_what_another_job_built_and_compiles_nothing() {
    let steps = steps_of(ACTION);
    for step in steps.iter().filter(|step| step.run.as_ref().is_some_and(|run| run.contains(" build "))) {
        let text: Vec<&str> = ACTION.lines().skip(step.line - 1).take(3).collect();
        assert!(text.contains(&"      if: inputs.only != 'walk'"), "{text:?}");
    }

    let at = std::env::temp_dir().join(format!("xtask-walk-pack-{}", std::process::id()));
    let (builds, walks) = (at.join("builds"), at.join("walks"));
    let programs =
        ["weft-control-plane", "weft-agent", "weft-router", "weft"].map(|b| format!("target/debug/{b}"));
    let kept = ["web/dashboard/out/index.html", "web/site/dist/index.html", "walk-releases/bin/plain/weft"];
    let left = ["walk-releases/weft.pem", "target/debug/weft-load"];
    for file in programs.iter().map(String::as_str).chain(kept).chain(left) {
        let file = builds.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "built").unwrap();
    }
    std::fs::create_dir_all(walks.join("walk-programs")).unwrap();
    let step = |name: &str, dir: &Path, releases: &str| {
        let releases = dir.join(releases);
        let env = [("WALK_RELEASES", releases.to_str().unwrap())];
        let (code, said, _) = run_of(ACTION, &steps, name, dir, &env);
        assert_eq!(code, Some(0), "{name}: {said}");
    };
    step("Pack what is walked", &builds, "walk-releases");
    let packed = "walk-programs/programs.tgz";
    std::fs::copy(builds.join(packed), walks.join(packed)).unwrap();
    step("Take what was built", &walks, "releases");
    std::fs::rename(walks.join("releases"), walks.join("walk-releases")).unwrap();
    for file in programs.iter().map(String::as_str).chain(kept) {
        assert!(walks.join(file).is_file(), "{file}");
    }
    for file in left {
        assert!(!walks.join(file).exists(), "{file}");
    }
    std::fs::remove_dir_all(&at).unwrap();
}
