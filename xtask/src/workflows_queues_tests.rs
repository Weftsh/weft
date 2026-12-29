//! `specs/tla/MainDeploys.tla`, held by the workflows it is about: each rule against the `concurrency` block that broke
//! it, as it stood in this repository until decision 0264, and against what the model's other broken versions do.

use super::problems;
use crate::own_tree::file;

/// The repository's own workflow.
fn own(name: &str) -> String {
    std::fs::read_to_string(file(&format!(".github/workflows/{name}"))).expect(name)
}

/// The repository's own workflow with `block` for its `concurrency`.
fn with(name: &str, block: &str) -> String {
    let text = own(name);
    let (before, rest) = text.split_once("\nconcurrency:\n").expect("a block");
    let (_, after) = rest.split_once("\n\n").expect("an empty line after it");
    format!("{before}\n{block}\n{after}")
}

/// `why` is said once of `name` with `block`, each time with what to write instead.
fn refused(name: &str, block: &str, why: &[(&str, &str)]) {
    let found = problems(name, &with(name, block));
    assert_eq!(found.len(), why.len(), "{name}, {block}: {found:?}");
    for ((_, said), (config, instead)) in found.iter().zip(why) {
        assert!(said.contains(config) && said.contains(instead), "{name}, {block}: {said}");
        assert!(file(&format!("specs/tla/{config}")).exists(), "{config} is not there");
    }
}

const CANCELS: &str = "MainDeploysMC.must-fail-cancels.cfg";
const ORDER: &str = "BuildTime.tla";
const BUILDS: &str = "MainDeploysMC.must-fail-builds.cfg";
const QUEUE: &str = "MainDeploysMC.must-fail-queue.cfg";
const SUPERSEDE: &str = "MainDeploysMC.must-fail-supersede.cfg";

#[test]
fn holds_the_workflows_to_the_queues_of_the_model() {
    for name in ["ci.yml", "deploy-build.yml", "deploy.yml", "main-again.yml"] {
        assert_eq!(problems(name, &own(name)), Vec::new(), "{name}");
    }
    let noted = "concurrency:\n  # Why.\n  group: 'deploy-build-${{ github.sha }}' # Why.\n  cancel-in-progress: false # Why.\n";
    assert_eq!(problems("deploy-build.yml", &with("deploy-build.yml", noted)), Vec::new());
    assert_eq!(problems("mac.yml", "concurrency:\n  group: x\n  cancel-in-progress: true\n"), Vec::new());
}

/// Word for word, the three blocks that lost commits CI had passed. The first had one group for a pull request too (#2184).
#[test]
fn refuses_the_queues_as_they_were() {
    refused(
        "ci.yml",
        "concurrency:\n  group: ci-${{ github.ref }}\n  cancel-in-progress: true\n",
        &[
            (ORDER, "github.event.pull_request.head.sha) || '' }}`"),
            (CANCELS, "write `cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}`"),
        ],
    );
    refused(
        "deploy-build.yml",
        "concurrency:\n  group: deploy-build-${{ github.ref }}\n  cancel-in-progress: true\n",
        &[
            (BUILDS, "write `group: deploy-build-${{ github.sha }}`"),
            (BUILDS, "write `cancel-in-progress: false`"),
        ],
    );
    refused(
        "deploy.yml",
        "concurrency:\n  group: deploy-production\n  cancel-in-progress: false\n",
        &[(QUEUE, "|| format('deploys-nothing-{0}', github.run_id) }}`")],
    );
}

#[test]
fn refuses_a_deploy_that_ends_another() {
    let text = own("deploy.yml");
    let found =
        problems("deploy.yml", &text.replace("cancel-in-progress: false", "cancel-in-progress: true"));
    assert!(found.len() == 1 && found[0].1.contains(SUPERSEDE), "{found:?}");
    assert!(file(&format!("specs/tla/{SUPERSEDE}")).exists());
}

/// The queue and the job ask the same: a run one lets deploy and the other does not would deploy beside another, or
/// take the place of one.
#[test]
fn refuses_a_queue_of_deploys_that_asks_other_than_the_job() {
    for (name, config) in [("deploy.yml", QUEUE), ("main-again.yml", "MainDeploysJobMC.cfg")] {
        let text = own(name);
        let (queue, job) = text.split_once("\njobs:\n").expect("jobs");
        let asks = "github.event.workflow_run.head_branch == 'main' &&";
        for changed in [
            format!("{}\njobs:\n{job}", queue.replace(asks, "")),
            format!("{queue}\njobs:\n{}", job.replace(asks, "")),
            format!("{queue}\njobs:\n{}", job.replace("    if: >-\n", "    unless: >-\n")),
        ] {
            assert_ne!(changed, text);
            let found = problems(name, &changed);
            assert!(found.len() == 1 && found[0].1.contains(config), "{name}: {found:?}");
        }
    }
}

#[test]
fn refuses_a_workflow_with_no_queue_and_a_job_with_its_own() {
    for name in ["ci.yml", "deploy-build.yml", "deploy.yml", "main-again.yml"] {
        for none in ["", "# concurrency:\n"] {
            assert_eq!(problems(name, &with(name, none)).len(), 2, "{name}");
        }
        for job in ["    concurrency:\n      group: x\n", "    concurrency: x\n"] {
            let text = own(name).replacen("    timeout-minutes:", &format!("{job}    timeout-minutes:"), 1);
            let found = problems(name, &text);
            assert!(
                found.len() == 1 && found[0].1.contains("a job's own `concurrency`"),
                "{name}: {found:?}"
            );
        }
    }
}
