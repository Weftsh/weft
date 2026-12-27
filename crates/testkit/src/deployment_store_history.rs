//! The part of the `DeploymentStore` contract about a project's alias read with its deployments, at one moment:
//! `weft_testkit::deployment_history_contract!((store, guard))`.

use weft_domain::{EnvTarget, ProductionAlias, Removed, Revision, RevisionStatus, Timestamp};
use weft_ports::{DeploymentStore, DeploymentStoreError};

use crate::deployment_store::{project, rev, revision};

/// A preview of the branch `feature`, ready.
fn preview(id: &str, of: &str) -> Revision {
    let made = revision(id, of, RevisionStatus::Ready, 1);
    Revision { branch: "feature".to_owned(), environment: EnvTarget::Preview, ..made }
}

async fn remove_previews(store: &impl DeploymentStore, of: &str) {
    let removed = Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
    let marked = store.remove_branch(&project(of), "feature", None, removed).await.unwrap();
    assert!(!marked.is_empty(), "{of} had a preview to remove");
}

/// Production of `of` is pointed at each of `ids` in turn, and then back if `rolled_back`.
async fn promoted(store: &impl DeploymentStore, of: &str, ids: &[&str], rolled_back: bool) {
    let mut alias = ProductionAlias::default();
    for id in ids {
        alias.promote(&rev(id), RevisionStatus::Ready, alias.version()).unwrap();
    }
    if rolled_back {
        alias.rollback(alias.version()).unwrap();
        alias = alias.passing_over([rev("rev_9")]);
    }
    store.save_alias(&project(of), &alias, 0).await.unwrap();
}

/// What `alias` and `revisions` give, whatever became of the project, and nothing of another.
pub async fn reads_a_projects_alias_with_its_deployments(store: &impl DeploymentStore) {
    let ready = RevisionStatus::Ready;
    // Deployed in turns, so that each project's stand between the others'.
    for (n, of) in ["prj_live", "prj_back", "prj_gone", "prj_new"].iter().cycle().take(12).enumerate() {
        store.add_revision(revision(&format!("rev_{n}"), of, ready, 1)).await.unwrap();
    }
    store.add_revision(preview("rev_p", "prj_gone")).await.unwrap();
    promoted(store, "prj_live", &["rev_0", "rev_4"], false).await;
    promoted(store, "prj_back", &["rev_1", "rev_5"], true).await;
    promoted(store, "prj_gone", &["rev_2"], false).await;
    remove_previews(store, "prj_gone").await;

    let expected: [(&str, Option<&str>, bool, &[&str]); 5] = [
        ("prj_live", Some("rev_4"), false, &["rev_8", "rev_4", "rev_0"]),
        ("prj_back", Some("rev_1"), true, &["rev_9", "rev_5", "rev_1"]),
        ("prj_gone", Some("rev_2"), false, &["rev_p", "rev_10", "rev_6", "rev_2"]),
        ("prj_new", None, false, &["rev_11", "rev_7", "rev_3"]),
        ("prj_none", None, false, &[]),
    ];
    for (of, serves, rolled_back, ids) in expected {
        let of = project(of);
        let (alias, made) = store.history(&of).await.unwrap();
        assert_eq!((alias.current().cloned(), alias.rolled_back()), (serves.map(rev), rolled_back), "{of}");
        assert_eq!(made.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ids, "{of}, newest first");
        assert_eq!(alias, store.alias(&of).await.unwrap(), "{of}");
        assert_eq!(made, store.revisions(&of).await.unwrap(), "{of}");
    }
}

/// "read-first" of `specs/tla/PreviewRemoval.tla` is what this holds a store against: a write that rests on what was read
/// is refused once a removal came after it, also where production never served anything.
pub async fn refuses_an_alias_read_with_deployments_removed_since(store: &impl DeploymentStore) {
    for (of, id, live) in [("prj_a", "rev_1", None), ("prj_b", "rev_2", Some("rev_3"))] {
        store.add_revision(preview(id, of)).await.unwrap();
        if let Some(live) = live {
            store.add_revision(revision(live, of, RevisionStatus::Ready, 1)).await.unwrap();
            promoted(store, of, &[live], false).await;
        }
        let (mut alias, made) = store.history(&project(of)).await.unwrap();
        assert!(made.iter().any(|r| r.id == rev(id) && !r.gone(&alias)), "{id} is there to promote");
        remove_previews(store, of).await;
        let read = alias.version();
        alias.promote(&rev(id), RevisionStatus::Ready, read).unwrap();
        let saved = store.save_alias(&project(of), &alias, read).await;
        assert_eq!(saved, Err(DeploymentStoreError::Conflict), "{of}");
        let (alias, made) = store.history(&project(of)).await.unwrap();
        assert_eq!(alias.current(), live.map(rev).as_ref(), "{of}");
        assert!(made.iter().any(|r| r.id == rev(id) && r.gone(&alias)), "read again, {id} is gone");
    }
}

#[macro_export]
macro_rules! deployment_history_contract {
    (async $make:expr, $run:path) => {
        mod deployment_history_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store_history; async $make, $run;
                reads_a_projects_alias_with_its_deployments,
                refuses_an_alias_read_with_deployments_removed_since);
        }
    };
    ($make:expr) => {
        mod deployment_history_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store_history; sync $make;
                reads_a_projects_alias_with_its_deployments,
                refuses_an_alias_read_with_deployments_removed_since);
        }
    };
}
