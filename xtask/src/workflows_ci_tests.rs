//! CI's workflow against what broke it, and the script of its `gates` job run as GitHub runs it.

use crate::temp_folder::{TempFolder, write_program};
use crate::test_programs::program;

use super::super::jobs;
use super::*;
use crate::changelog::repo::Repo;
use crate::own_tree::{file, whole};

fn ci() -> String {
    std::fs::read_to_string(file(".github/workflows/ci.yml")).unwrap()
}

fn found(text: &str) -> Vec<String> {
    problems(text, &jobs(text)).into_iter().map(|(_, problem)| problem).collect()
}

#[test]
fn passes_cis_own_workflow() {
    assert_eq!(found(&ci()), Vec::<String>::new());
}

/// The `gates` job's script, run with what GitHub would give it. `said` is the plan's word for each leg that may be
/// skipped, `ended` how that leg ended.
fn gates(plan: &str, lint: &str, said: [&str; 9], ended: [&str; 9]) -> bool {
    let text = ci();
    let jobs = jobs(&text);
    let step = jobs.iter().find(|job| job.name == "gates").unwrap().steps.first().unwrap();
    let mut command = program("bash");
    command.args(["-eo", "pipefail", "-c", step.run.as_deref().unwrap()]);
    for (name, value) in &step.env {
        let from = value.trim_start_matches("${{ needs.").trim_end_matches(" }}");
        let leg = |name: &str| {
            let shaken = ["shake", "shake_dashboard", "shake_containers"];
            let others = ["rust", "containers", "coverage", "specs", "site", "dashboard"];
            shaken.iter().chain(&others).position(|l| *l == name)
        };
        let given = match (from.strip_prefix("plan.outputs."), from.strip_suffix(".result")) {
            (Some(output), _) => said[leg(output).unwrap()],
            (_, Some("plan")) => plan,
            (_, Some("lint")) => lint,
            (_, Some(job)) => ended[leg(job).unwrap()],
            _ => panic!("{name} is given {value}"),
        };
        command.env(name, given);
    }
    command.output().unwrap().status.success()
}

const ALL: [&str; 9] = ["true"; 9];
const PASSED: [&str; 9] = ["success"; 9];

#[test]
fn the_required_check_passes_when_every_leg_did_what_the_plan_said() {
    assert!(gates("success", "success", ALL, PASSED));
    assert!(gates("success", "success", ["false"; 9], ["skipped"; 9]));
    let some = std::array::from_fn(|at| if at % 2 == 0 { "true" } else { "false" });
    let ended = std::array::from_fn(|at| if at % 2 == 0 { "success" } else { "skipped" });
    assert!(gates("success", "success", some, ended));
}

/// Before, a plan whose command failed left its output empty, the browser legs were skipped for it, and the required
/// check, which took any skip, passed.
#[test]
fn the_required_check_fails_on_a_leg_skipped_that_the_plan_did_not_say_to_skip() {
    for at in 0..9 {
        for said in ["", "true", "maybe"] {
            let (mut plan, mut ended) = (ALL, PASSED);
            plan[at] = said;
            ended[at] = "skipped";
            assert!(!gates("success", "success", plan, ended), "leg {at}, said {said:?}, skipped");
        }
        for bad in ["failure", "cancelled", ""] {
            for said in ["true", "false"] {
                let (mut plan, mut ended) = (ALL, PASSED);
                plan[at] = said;
                ended[at] = bad;
                assert!(!gates("success", "success", plan, ended), "leg {at}, said {said:?}, ended {bad:?}");
            }
        }
    }
    for bad in ["failure", "cancelled", "skipped", ""] {
        assert!(!gates(bad, "success", ALL, PASSED), "plan {bad:?}");
        assert!(!gates("success", bad, ALL, PASSED), "lint {bad:?}");
    }
}

/// `pull_request.base.sha` often trails the `main` a run merged into: from there, another's test would stop this change.
#[test]
fn the_tests_of_a_pull_request_are_shaken_from_the_main_it_is_merged_into() {
    let text = ci();
    let jobs = jobs(&text);
    let run = |job: &str, part: &str| {
        let job = jobs.iter().find(|one| one.name == job).unwrap();
        job.steps.iter().filter_map(|s| s.run.clone()).find(|run| run.contains(part))
    };
    let fetch = run("shake", "git fetch").unwrap();
    assert_eq!(run("shake_dashboard", "git fetch").as_ref(), Some(&fetch));
    assert_eq!(run("shake_containers", "git fetch").as_ref(), Some(&fetch));
    let repo = Repo::new("shake-job");
    repo.branch("change", "main", &["The change"]);
    let base = repo.git(&["rev-parse", "main"]);
    repo.git(&["checkout", "-q", "main"]);
    repo.commit("Main goes on");
    let main = repo.git(&["rev-parse", "main"]);
    repo.merge("main", 1, "change");
    repo.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let clone = repo.shallow("main", "1");
    let env = clone.dir.join(".git/env");
    let ran = program("bash")
        .args(["-eo", "pipefail", "-c", &fetch])
        .current_dir(&clone.dir)
        .env("BASE", &base)
        .env("GITHUB_ENV", &env)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    assert_eq!(std::fs::read_to_string(env).unwrap(), format!("MAIN={main}\n"));
    assert_eq!(clone.git(&["cat-file", "-t", &main]), "commit");
    let shaken = |job| run(job, "cargo xtask").unwrap();
    assert_eq!(shaken("shake"), "cargo xtask shake --base \"$MAIN\"");
    assert_eq!(shaken("shake_dashboard"), "cargo xtask shake --dashboard --base \"$MAIN\"");
    assert_eq!(shaken("shake_containers"), "cargo xtask shake --containers --base \"$MAIN\"");
}

/// The two run the same tests: with another runsc or without CRIU, one is red where the other is green.
#[test]
fn the_shaken_container_tests_have_what_the_container_tests_have_and_leave_no_file_and_no_cache() {
    let text = ci();
    let body = |name: &str| jobs(&text).into_iter().find(|job| job.name == name).unwrap().body;
    let (shaken, containers) = (body("shake_containers"), body("containers"));
    // From the pinned toolchain to the last tool, and the versions the job names.
    let installs = |body: &str| {
        let from = body.find("- name: Read the pinned toolchain").unwrap();
        let to = body.rfind("- name: ").unwrap();
        let versions: Vec<&str> = body.lines().filter(|line| line.contains(" RUNSC")).collect();
        assert_eq!(versions.len(), 2, "{versions:?}");
        (versions.join("\n"), body[from..to].replace("actions/cache/restore@", "actions/cache@"))
    };
    assert_eq!(installs(&shaken), installs(&containers));
    assert!(!shaken.contains("upload-artifact") && !shaken.contains("actions/cache@"), "{shaken}");
    assert!(shaken.contains("save-if: false"), "{shaken}");
}

/// Anyone may read an artifact, and a page that failed may show a key: this job's log says enough. Its caches are the
/// `dashboard` job's, which that one saves on main.
#[test]
fn the_shaken_dashboard_scenarios_leave_no_file_and_no_cache() {
    let text = ci();
    let jobs = jobs(&text);
    let body = &jobs.iter().find(|job| job.name == "shake_dashboard").unwrap().body;
    assert!(!body.contains("upload-artifact") && !body.contains("actions/cache@"), "{body}");
    assert!(body.contains("shared-key: ci-dashboard") && body.contains("save-if: false"), "{body}");
}

#[test]
fn refuses_a_leg_that_may_be_skipped_without_the_aggregator_reading_why() {
    let text = ci().replace("          WANT_SITE: ${{ needs.plan.outputs.site }}\n", "");
    assert!(
        found(&text).iter().any(|p| p.contains("does not read `needs.plan.outputs.site`")),
        "{:?}",
        found(&text)
    );
    let text = ci().replace(
        "if: needs.plan.outputs.site == 'true'",
        "if: needs.plan.outputs.site == 'true' && github.event_name == 'push'",
    );
    assert!(found(&text).iter().any(|p| p.contains("by one word of the plan")), "{:?}", found(&text));
}

#[test]
fn refuses_a_word_of_the_plan_nothing_says() {
    let text = ci().replace("needs.plan.outputs.semgrep == 'true'", "needs.plan.outputs.semgrip == 'true'");
    assert!(found(&text).iter().any(|p| p.contains("semgrip")), "{:?}", found(&text));
    let text = ci().replace("      semgrep: ${{ steps.want.outputs.semgrep }}\n", "");
    assert!(found(&text).iter().any(|p| p.contains("the plan job does not declare")), "{:?}", found(&text));
}

#[test]
fn refuses_a_query_that_takes_a_forks_main_for_ours() {
    // As ci.yml, the pre-push hook and tools/ci-wait.sh each had it.
    for line in [
        r#"passed=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?branch=main&status=success&per_page=1" \"#,
        r#"newest() { api "$runs?branch=main&per_page=1${1:-}" --jq "x"; }"#,
        r#"runs="repos/x/y/actions/workflows/ci.yml/runs?branch=main&status=completed&per_page=20""#,
    ] {
        assert!(asks_for_mains_runs(line), "{line}");
    }
    let files = crate::scan::repo_files(whole()).unwrap();
    assert_eq!(trusts_a_forks_run(whole(), &files), Vec::<String>::new());
}

/// The scripts of the plan's two steps that fetch: the base, then main and the history.
fn plans_fetches() -> Vec<String> {
    let text = ci();
    let jobs = jobs(&text);
    let plan = jobs.iter().find(|job| job.name == "plan").unwrap();
    let steps: Vec<_> =
        plan.steps.iter().filter_map(|s| s.run.clone()).filter(|run| run.contains("git fetch")).collect();
    assert_eq!(steps.len(), 2, "{steps:?}");
    steps
}

/// The next test fails without the base's filter only where git has the bug, so this one reads the steps, on any git.
/// The base's fetch looks as if it could do without, like the other jobs' own: they fetch no history after it. Here,
/// without it, git 2.56.1 stops with a `BUG:` on every branch that merged the newest main.
#[test]
fn every_fetch_of_the_plan_has_a_filter() {
    let steps = plans_fetches();
    let fetches: Vec<_> = steps.iter().flat_map(|s| s.lines()).filter(|l| l.contains("git fetch")).collect();
    assert_eq!(fetches.len(), 3, "{fetches:?}");
    for fetch in fetches {
        assert!(fetch.contains(" --filter="), "no filter, so git 2.56.1 stops with a `BUG:`: {fetch}");
    }
}

/// #545 got no CI: its branch had merged the newest main, as every one here does, and git 2.56.1 stopped with a `BUG:`
/// where the plan's job fetched the history without its files (`--filter`) into a clone that had main's tip alone.
#[test]
fn the_plan_gets_the_history_of_a_branch_that_merged_the_newest_main() {
    let repo = Repo::new("newest-main");
    repo.branch("a", "v0.1.0", &["One of a"]);
    repo.branch("b", "v0.1.0", &["One of b"]);
    repo.merge("main", 1, "a");
    repo.git(&["checkout", "-q", "b"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge main", "main"]);
    let base = repo.git(&["rev-parse", "main"]);
    repo.merge("main", 2, "b");
    let merged = repo.git(&["rev-parse", "main"]);
    repo.git(&["config", "uploadpack.allowFilter", "true"]);
    repo.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);

    // What actions/checkout leaves: the one commit GitHub made of the two.
    let clone = Repo { dir: TempFolder::new("notes-plan") };
    clone.git(&["init", "-q"]);
    // As much as CI fetches stays in packs; git would unpack this little, and then not stop on the base's fetch.
    clone.git(&["config", "fetch.unpackLimit", "1"]);
    clone.git(&["remote", "add", "origin", &format!("file://{}", repo.dir.display())]);
    clone.git(&["fetch", "-q", "--depth=1", "origin", &merged]);
    clone.git(&["checkout", "-q", "FETCH_HEAD"]);
    for step in plans_fetches() {
        let ran = program("bash")
            .args(["-eo", "pipefail", "-c", &step])
            .current_dir(&clone.dir)
            .env("BASE", &base)
            .env("GITHUB_SHA", &merged)
            .env("GITHUB_EVENT_NAME", "pull_request")
            .env("GITHUB_ENV", clone.dir.join(".git/env"))
            .env("GITHUB_OUTPUT", clone.dir.join(".git/output"))
            .output()
            .unwrap();
        assert!(ran.status.success(), "{step}\n{}", String::from_utf8_lossy(&ran.stderr));
    }
    assert_eq!(clone.git(&["log", "--format=%s", "HEAD^1..HEAD^2"]), "Merge main\nOne of b");
    assert_eq!(clone.git(&["diff", "--name-only", "HEAD^1", "HEAD"]), "specs/features/b.feature");
}

/// `mac.yml` takes the Caddy that ci.yml names: with a second job that named it too, its step wrote two lines where GitHub
/// takes one, and the Mac's run stopped there.
#[test]
fn the_mac_reads_one_caddy_from_cis_workflow() {
    let mac = std::fs::read_to_string(file(".github/workflows/mac.yml")).unwrap();
    let jobs = jobs(&mac);
    let mut steps = jobs.iter().flat_map(|job| &job.steps).filter_map(|step| step.run.as_deref());
    let step = steps.find(|run| run.contains("ci.yml")).unwrap();
    let read = file(".github/workflows/ci.yml");
    let root = read.ancestors().nth(3).unwrap();
    let env = std::env::temp_dir().join(format!("weft-xtask-mac-caddy-{}", std::process::id()));
    let mut command = program("bash");
    command.args(["-eo", "pipefail", "-c", step]).current_dir(root).env("GITHUB_ENV", &env);
    assert!(command.output().unwrap().status.success());
    let said = std::fs::read_to_string(&env).unwrap();
    std::fs::remove_file(&env).unwrap();
    assert!(said.starts_with("CADDY=2") && said.lines().count() == 1, "{said:?}");
}

/// Half an answer went for "no run passed", and the base stayed the commit before the push: a red one, whose gates were
/// then left out. What nobody can say passed is no base, and with none every gate runs (#1275).
#[test]
fn a_push_is_checked_against_a_commit_that_passed_or_against_none() {
    let text = ci();
    let jobs = jobs(&text);
    let mut steps = jobs.iter().flat_map(|job| &job.steps).filter_map(|step| step.run.as_deref());
    let step = steps.find(|run| run.contains("main-runs.sh")).unwrap();
    let asks = file("tools/lib/main-runs.sh");
    let root = asks.ancestors().nth(3).unwrap();
    let dir = std::env::temp_dir().join(format!("weft-xtask-base-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let pushed = r#"echo '[{"id": 5, "head_sha": "pushed"}]'"#;
    let by_hand = r#"echo '[{"id": 7, "head_sha": "byhand"}]'"#;
    for (push, dispatch, base) in [
        (pushed, by_hand, "byhand"),
        (pushed, "echo '[]'", "pushed"),
        (pushed, "exit 1", "unknown"),
        ("exit 1", by_hand, "unknown"),
        ("echo '[]'", "echo '[]'", "unknown"),
    ] {
        let gh = format!("#!/bin/sh\ncase $2 in *event=push*) {push} ;; *) {dispatch} ;; esac\n");
        write_program(&dir.join("gh"), &gh);
        std::fs::write(dir.join("env"), "").unwrap();
        let ran = program("bash")
            .args(["-eo", "pipefail", "-c", step])
            .current_dir(root)
            .env("PATH", &path)
            .env("BASE", "red")
            .env("GITHUB_ENV", dir.join("env"))
            .output()
            .unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
        let said = std::fs::read_to_string(dir.join("env")).unwrap();
        assert_eq!(said, format!("BASE={base}\n"), "pushes: {push}; by hand: {dispatch}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(crate::affected::changed_files(root, "unknown").unwrap(), None);
}

/// Without the base a leg took every gate for wanted, and left out what another leg has then: `lint` every model, `rust`
/// every crate with a coverage floor. The plan had started no such leg, so nobody ran them, and the run was green
/// (#1377). Only the plan may go on without a base, and then it hands every leg none.
#[test]
fn no_leg_goes_on_without_the_base_the_plan_compared_with() {
    let dir = TempFolder::new("base-not-fetched");
    // It has the merge that is checked out, and can fetch nothing.
    write_program(&dir.join("git"), "#!/bin/sh\n[ \"$1\" = cat-file ] && echo parent c0ffee\n");
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let passes = |step: &str, event: &str, base: &str| {
        let mut command = program("bash");
        command.args(["-eo", "pipefail", "-c", step]).env("PATH", &path).env("BASE", base);
        command.env("GITHUB_OUTPUT", dir.join("output")).env("GITHUB_ENV", dir.join("env"));
        command.env("GITHUB_EVENT_NAME", event);
        command.output().unwrap().status.success()
    };
    let text = ci();
    let jobs = jobs(&text);
    let mut legs = 0;
    for job in jobs.iter().filter(|job| job.body.contains("cargo xtask ci --base")) {
        let mut steps = job.steps.iter().filter_map(|step| step.run.as_deref());
        let fetch = steps.find(|run| run.contains("git fetch")).unwrap();
        assert!(!passes(fetch, "pull_request", "c0ffee"), "{} goes on without its base: {fetch}", job.name);
        assert!(
            passes(fetch, "pull_request", "unknown"),
            "{} stops where the plan had no base: {fetch}",
            job.name
        );
        legs += 1;
    }
    assert_eq!(legs, 7, "the legs that compare with a base");
    // Empty on a run started by hand; a pull request has its own whatever it is given.
    let hand = "workflow_dispatch";
    for (event, base) in [("push", "c0ffee"), ("push", "unknown"), (hand, ""), ("pull_request", "")] {
        for file in ["output", "env"] {
            std::fs::write(dir.join(file), "").unwrap();
        }
        assert!(passes(&plans_fetches()[0], event, base), "{event} {base:?}");
        assert_eq!(
            std::fs::read_to_string(dir.join("output")).unwrap(),
            "base=unknown\n",
            "{event} {base:?}"
        );
        assert_eq!(std::fs::read_to_string(dir.join("env")).unwrap(), "BASE=unknown\n", "{event} {base:?}");
    }
}

/// A leg without the line got the workflow's own `BASE`, a pull request's previous head, and nothing said so (#2341).
#[test]
fn refuses_a_leg_that_does_not_take_the_plans_base() {
    let text = ci();
    let (line, ask) = ("      BASE: ${{ needs.plan.outputs.base }}\n", "cargo xtask ci --base \"$BASE\" ");
    let (needs, run) = ("    needs: plan\n", "        run: cargo xtask ci ");
    let legs = jobs(&text).into_iter().filter(|job| job.body.contains(ask)).map(|job| job.name);
    for leg in legs {
        let (before, job) = text.split_once(&format!("\n  {leg}:\n")).unwrap();
        // In a step of its own: some legs' step has an `env` already.
        let job = job.replacen(run, &format!("        run: a\n      - name: b\n{run}"), 1);
        for (had, has) in [
            (line, ""),
            (line, "      # BASE: ${{ needs.plan.outputs.base }}\n"),
            (line, "      BASE: ${{ github.event.before }}\n"),
            (line, "      BASE: \"\"\n"),
            (ask, "cargo xtask ci "),
            (ask, "cargo xtask ci --base origin/main "),
            (needs, ""),
            (needs, "    needs: [lint]\n"),
            (run, "        env:\n          BASE: ${{ github.event.before }}\n        run: cargo xtask ci "),
            (run, "        env:\n          A: b\n          \"BASE\": \"\"\n        run: cargo xtask ci "),
            (run, "        env: { BASE: main }\n        run: cargo xtask ci "),
            (run, "        env:\n          <<: *others\n        run: cargo xtask ci "),
        ] {
            let said = found(&format!("{before}\n  {leg}:\n{}", job.replacen(had, has, 1)));
            assert!(
                matches!(&said[..], [one] if one.starts_with(&format!("`{leg}` does not run"))),
                "{has}: {said:?}"
            );
        }
        let other = job.replacen(run, &format!("        env: # Why.\n          A: $BASE\n{run}"), 1);
        assert_eq!(found(&format!("{before}\n  {leg}:\n{other}")), Vec::<String>::new());
    }
}
