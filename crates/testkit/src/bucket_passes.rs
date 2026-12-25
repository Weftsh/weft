//! The `BucketPasses` contract (decision 0258), which holds a store to `SweepReads` and `SweepNotes` of
//! `specs/tla/PreviewRemoval.tla`: `weft_testkit::bucket_passes_contract!((store, guard))`. The model's names for what goes
//! wrong are in quotes.

use weft_domain::{Removed, Revision, RevisionStatus, Timestamp};
use weft_ports::{BucketPasses, DeploymentStore, Uncleared};

use crate::deployment_store::{project, rev, revision};

const BRANCH: &str = "feature/login";

const fn at(millis: u64) -> Timestamp {
    Timestamp::from_millis(millis)
}

/// Previews of [`BRANCH`], removed.
async fn removed(store: &impl DeploymentStore, of: &str, ids: &[&str]) {
    for id in ids {
        let made = revision(id, of, RevisionStatus::Ready, 1);
        store.add_revision(Revision { branch: BRANCH.to_owned(), ..made }).await.unwrap();
    }
    let by_ada = Removed { at: at(1), by: "ada".to_owned() };
    store.remove_branch(&project(of), BRANCH, None, by_ada).await.unwrap();
}

async fn waiting(store: &impl BucketPasses, of: &[&str], first_by: u64, most: usize) -> Vec<Uncleared> {
    let projects: Vec<_> = of.iter().map(|id| project(id)).collect();
    store.uncleared(&projects, at(first_by), most).await.unwrap()
}

/// Those of `prj_a` that wait, by name.
async fn ids(store: &impl BucketPasses, first_by: u64) -> Vec<String> {
    waiting(store, &["prj_a"], first_by, 9).await.iter().map(|one| one.revision.to_string()).collect()
}

/// "once", and "since-removal": the last pass waits for the first, however long ago the removal was.
pub async fn gives_a_gone_deployment_twice_and_never_again(store: &(impl DeploymentStore + BucketPasses)) {
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    assert_eq!(ids(store, 99).await, [""; 0], "it was not removed");
    removed(store, "prj_a", &["rev_2"]).await;
    let first = waiting(store, &["prj_a"], 0, 9).await;
    let one = |first| Uncleared { project: project("prj_a"), revision: rev("rev_2"), first };
    assert_eq!(first, [one(None)]);
    store.note_pass(&first[0], at(50)).await.unwrap();
    assert_eq!(ids(store, 49).await, [""; 0], "its day is not over");
    let last = waiting(store, &["prj_a"], 50, 9).await;
    assert_eq!(last, [one(Some(at(50)))]);
    store.note_pass(&last[0], at(150)).await.unwrap();
    assert_eq!(ids(store, 999).await, [""; 0], "it is done with");
}

/// Another control plane noted the same pass: what this one saw is over, and counts for nothing.
pub async fn notes_a_pass_two_made_at_once_once(store: &(impl DeploymentStore + BucketPasses)) {
    removed(store, "prj_a", &["rev_1"]).await;
    let first = waiting(store, &["prj_a"], 0, 9).await.remove(0);
    store.note_pass(&first, at(50)).await.unwrap();
    store.note_pass(&first, at(60)).await.unwrap();
    let last = waiting(store, &["prj_a"], 50, 9).await.remove(0);
    assert_eq!(last.first, Some(at(50)), "neither the last pass, nor a later first");
}

/// "hasty": what production serves or can go back to waits for nothing until production lets go of it.
pub async fn gives_nothing_production_keeps(store: &(impl DeploymentStore + BucketPasses)) {
    let ready = RevisionStatus::Ready;
    let shop = project("prj_a");
    let mut alias = store.alias(&shop).await.unwrap();
    for id in ["rev_1", "rev_2"] {
        alias.promote(&rev(id), ready, alias.version()).unwrap();
    }
    store.save_alias(&shop, &alias, 0).await.unwrap();
    removed(store, "prj_a", &["rev_1", "rev_2", "rev_3"]).await;
    assert_eq!(ids(store, 99).await, ["rev_3"], "production serves rev_2 and can go back to rev_1");
    let mut alias = store.alias(&shop).await.unwrap();
    let read = alias.version();
    alias.rollback(read).unwrap();
    store.save_alias(&shop, &alias, read).await.unwrap();
    assert_eq!(ids(store, 99).await, ["rev_2", "rev_3"], "production let go of rev_2");
}

pub async fn gives_the_oldest_of_the_projects_asked_for_up_to_a_most(
    store: &(impl DeploymentStore + BucketPasses),
) {
    removed(store, "prj_a", &["rev_1", "rev_2", "rev_3"]).await;
    removed(store, "prj_b", &["rev_4"]).await;
    let named = async |of: &[&str], most| {
        let found = waiting(store, of, 99, most).await;
        found.iter().map(|one| format!("{}/{}", one.project, one.revision)).collect::<Vec<_>>()
    };
    assert_eq!(named(&["prj_a"], 2).await, ["prj_a/rev_1", "prj_a/rev_2"]);
    assert_eq!(named(&["prj_b"], 9).await, ["prj_b/rev_4"]);
    assert_eq!(named(&["prj_a", "prj_b"], 9).await.len(), 4);
    assert_eq!(named(&[], 9).await, [""; 0]);
    // A pass over one that is not that project's notes nothing of it.
    let another = Uncleared { project: project("prj_c"), revision: rev("rev_9"), first: None };
    store.note_pass(&another, at(50)).await.unwrap();
    assert_eq!(named(&["prj_a", "prj_b"], 9).await.len(), 4);
}

#[macro_export]
macro_rules! bucket_passes_contract {
    (async $make:expr, $run:path) => {
        mod bucket_passes_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(bucket_passes; async $make, $run;
                gives_a_gone_deployment_twice_and_never_again, notes_a_pass_two_made_at_once_once,
                gives_nothing_production_keeps, gives_the_oldest_of_the_projects_asked_for_up_to_a_most);
        }
    };
    ($make:expr) => {
        mod bucket_passes_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(bucket_passes; sync $make;
                gives_a_gone_deployment_twice_and_never_again, notes_a_pass_two_made_at_once_once,
                gives_nothing_production_keeps, gives_the_oldest_of_the_projects_asked_for_up_to_a_most);
        }
    };
}
