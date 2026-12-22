//! CI's workflow against what broke it, and the script of its `gates` job run as GitHub runs it.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::super::jobs;
use super::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn ci() -> String {
    std::fs::read_to_string(root().join(".github/workflows/ci.yml")).unwrap()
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
fn gates(plan: &str, lint: &str, said: [&str; 5], ended: [&str; 5]) -> bool {
    let text = ci();
    let jobs = jobs(&text);
    let step = jobs.iter().find(|job| job.name == "gates").unwrap().steps.first().unwrap();
    let mut command = Command::new("bash");
    command.args(["-eo", "pipefail", "-c", step.run.as_deref().unwrap()]);
    for (name, value) in &step.env {
        let from = value.trim_start_matches("${{ needs.").trim_end_matches(" }}");
        let leg = |name: &str| {
            ["rust", "containers", "coverage", "site", "dashboard"].iter().position(|l| *l == name)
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

const ALL: [&str; 5] = ["true"; 5];
const PASSED: [&str; 5] = ["success"; 5];

#[test]
fn the_required_check_passes_when_every_leg_did_what_the_plan_said() {
    assert!(gates("success", "success", ALL, PASSED));
    assert!(gates("success", "success", ["false"; 5], ["skipped"; 5]));
    let some = ["true", "false", "true", "false", "true"];
    assert!(gates("success", "success", some, ["success", "skipped", "success", "skipped", "success"]));
}

/// Before, a plan whose command failed left its output empty, the browser legs were skipped for it, and the required
/// check, which took any skip, passed.
#[test]
fn the_required_check_fails_on_a_leg_skipped_that_the_plan_did_not_say_to_skip() {
    for at in 0..5 {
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
    let files = crate::scan::repo_files(&root()).unwrap();
    assert_eq!(trusts_a_forks_run(&root(), &files), Vec::<String>::new());
}
