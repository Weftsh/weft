//! The `DeletedBranches` contract (decision 0258), which holds a store to `Deletion`, `Push`, `PushAdds`, `DeployAgain` and
//! `PassRemoves` of `specs/tla/PreviewRemoval.tla`: `weft_testkit::deleted_branches_contract!((store, guard))`. The model's
//! names for what goes wrong are in quotes.

use weft_domain::{EnvTarget, Removed, Revision, RevisionStatus, Timestamp, WaitingRemoval};
use weft_ports::{DeletedBranches, DeploymentStore};

use crate::deployment_store::{project, rev, revision};

const BRANCH: &str = "feature/login";

const fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(millis)
}

fn preview(id: &str, project: &str) -> Revision {
    let made = revision(id, project, RevisionStatus::Ready, 1);
    Revision { branch: BRANCH.to_owned(), environment: EnvTarget::Preview, ..made }
}

/// GitHub says that the branch of `prj_a` was deleted, and its preview goes at `due`.
async fn deleted(store: &impl DeletedBranches, due: u64) {
    store.branch_deleted(&project("prj_a"), BRANCH, at(due)).await.unwrap();
}

/// What a pass removes at `now` of the branch of `prj_a`.
async fn goes(store: &impl DeletedBranches, now: u64) -> Vec<String> {
    let removed = Removed { at: at(now), by: "github".to_owned() };
    let gone = store.remove_due(&project("prj_a"), BRANCH, removed).await.unwrap();
    gone.iter().map(ToString::to_string).collect()
}

async fn due(store: &impl DeletedBranches, now: u64) -> Vec<(String, String)> {
    let due = store.due_removals(at(now)).await.unwrap();
    due.into_iter().map(|(project, branch)| (project.to_string(), branch)).collect()
}

async fn waiting(store: &impl DeletedBranches, of: &str) -> Vec<String> {
    store.waiting_removals(&project(of)).await.unwrap().into_keys().collect()
}

/// "by-name": what a person deployed since stays, also when GitHub says it again.
pub async fn waits_from_the_first_deletion_and_takes_what_there_was_by_then(
    store: &(impl DeploymentStore + DeletedBranches),
) {
    for id in ["rev_1", "rev_2"] {
        store.add_revision(preview(id, "prj_a")).await.unwrap();
    }
    deleted(store, 10).await;
    store.add_revision(preview("rev_3", "prj_a")).await.unwrap();
    deleted(store, 20).await;
    let first = WaitingRemoval { newest: rev("rev_2"), due: at(10) };
    let waits = store.waiting_removals(&project("prj_a")).await.unwrap();
    assert_eq!(waits.into_iter().collect::<Vec<_>>(), [(BRANCH.to_owned(), first)]);
    assert_eq!(goes(store, 10).await, ["rev_2", "rev_1"]);
    let all = store.revisions(&project("prj_a")).await.unwrap();
    let by = |id: &str| all.iter().find(|r| r.id == rev(id)).unwrap().removed.clone();
    assert_eq!(by("rev_2"), Some(Removed { at: at(10), by: "github".to_owned() }));
    assert_eq!(by("rev_3"), None);
    assert_eq!(goes(store, 30).await, [""; 0], "it is taken once");
    assert!(waiting(store, "prj_a").await.is_empty() && due(store, 30).await.is_empty());
}

/// "trusting": a pass that looked too early, or on what another took, removes nothing.
pub async fn takes_only_what_is_due(store: &(impl DeploymentStore + DeletedBranches)) {
    for (id, of) in [("rev_1", "prj_a"), ("rev_2", "prj_b")] {
        store.add_revision(preview(id, of)).await.unwrap();
    }
    deleted(store, 10).await;
    store.branch_deleted(&project("prj_b"), BRANCH, at(9)).await.unwrap();
    let of = |project: &str| (project.to_owned(), BRANCH.to_owned());
    assert_eq!(due(store, 8).await, []);
    assert_eq!(due(store, 9).await, [of("prj_b")]);
    assert_eq!(due(store, 10).await, [of("prj_b"), of("prj_a")], "the longest due first");
    assert_eq!(goes(store, 9).await, [""; 0]);
    assert_eq!(waiting(store, "prj_a").await, [BRANCH], "it still waits");
    assert_eq!(goes(store, 10).await, ["rev_1"]);
    assert_eq!(due(store, 10).await, [of("prj_b")], "another project's is its own");
}

pub async fn writes_nothing_where_the_branch_has_no_preview(
    store: &(impl DeploymentStore + DeletedBranches),
) {
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    store.add_revision(preview("rev_2", "prj_b")).await.unwrap();
    let productions = Revision { promoted_from: Some(rev("rev_1")), ..preview("rev_3", "prj_a") };
    store.add_revision(productions).await.unwrap();
    deleted(store, 10).await;
    assert!(waiting(store, "prj_a").await.is_empty(), "a branch never deployed");
    store.add_revision(preview("rev_4", "prj_a")).await.unwrap();
    let by_ada = Removed { at: at(2), by: "ada".to_owned() };
    store.remove_branch(&project("prj_a"), BRANCH, None, by_ada).await.unwrap();
    deleted(store, 10).await;
    assert!(waiting(store, "prj_a").await.is_empty(), "one removed already");
}

/// "quiet": a push that builds nothing too.
pub async fn a_push_calls_off_the_removal_of_its_branch_alone(
    store: &(impl DeploymentStore + DeletedBranches),
) {
    let other = Revision { branch: "feature/cart".to_owned(), ..preview("rev_2", "prj_a") };
    for made in [preview("rev_1", "prj_a"), other, preview("rev_3", "prj_b")] {
        let (project, branch) = (made.project.clone(), made.branch.clone());
        store.add_revision(made).await.unwrap();
        store.branch_deleted(&project, &branch, at(10)).await.unwrap();
    }
    store.branch_pushed(&project("prj_a"), BRANCH).await.unwrap();
    assert_eq!(goes(store, 10).await, [""; 0]);
    assert_eq!(waiting(store, "prj_a").await, ["feature/cart"]);
    assert_eq!(waiting(store, "prj_b").await, [BRANCH]);
    deleted(store, 20).await;
    assert_eq!(goes(store, 10).await, [""; 0], "deleted again, it has 7 days again");
    assert_eq!(goes(store, 20).await, ["rev_1"]);
}

/// "called-off-once".
pub async fn a_pushed_deployment_calls_off_what_began_to_wait_since_the_push_arrived(
    store: &(impl DeploymentStore + DeletedBranches),
) {
    store.add_revision(preview("rev_1", "prj_a")).await.unwrap();
    deleted(store, 10).await;
    let pushed = Revision { commit_message: Some("Fix the cart".to_owned()), ..preview("rev_2", "prj_a") };
    store.add_pushed(pushed.clone()).await.unwrap();
    assert_eq!(store.revision(&project("prj_a"), &rev("rev_2")).await.unwrap(), Some(pushed));
    assert!(waiting(store, "prj_a").await.is_empty());
    deleted(store, 20).await;
    assert_eq!(goes(store, 20).await, ["rev_2", "rev_1"], "the next deletion takes the newest too");
}

/// "redeployed".
pub async fn deploys_no_preview_again_whose_removal_waits(store: &(impl DeploymentStore + DeletedBranches)) {
    store.add_revision(preview("rev_1", "prj_a")).await.unwrap();
    assert!(store.add_unless_waiting(preview("rev_2", "prj_a")).await.unwrap());
    deleted(store, 10).await;
    assert!(!store.add_unless_waiting(preview("rev_3", "prj_a")).await.unwrap());
    assert!(store.add_unless_waiting(preview("rev_4", "prj_b")).await.unwrap(), "another project's");
    let all = store.revisions(&project("prj_a")).await.unwrap();
    assert_eq!(all.iter().map(|r| r.id.to_string()).collect::<Vec<_>>(), ["rev_2", "rev_1"]);
}

#[macro_export]
macro_rules! deleted_branches_contract {
    (async $make:expr, $run:path) => {
        mod deleted_branches_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deleted_branches; async $make, $run;
                waits_from_the_first_deletion_and_takes_what_there_was_by_then,
                takes_only_what_is_due,
                writes_nothing_where_the_branch_has_no_preview,
                a_push_calls_off_the_removal_of_its_branch_alone,
                a_pushed_deployment_calls_off_what_began_to_wait_since_the_push_arrived,
                deploys_no_preview_again_whose_removal_waits);
        }
    };
    ($make:expr) => {
        mod deleted_branches_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deleted_branches; sync $make;
                waits_from_the_first_deletion_and_takes_what_there_was_by_then,
                takes_only_what_is_due,
                writes_nothing_where_the_branch_has_no_preview,
                a_push_calls_off_the_removal_of_its_branch_alone,
                a_pushed_deployment_calls_off_what_began_to_wait_since_the_push_arrived,
                deploys_no_preview_again_whose_removal_waits);
        }
    };
}
