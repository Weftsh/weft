//! The `KeyedServers` and `KeyedRevisions` contracts (decision 0176): `weft_testkit::keyed_servers_contract!((store,
//! guard))` for a store that is a `ServerStore` too, and `keyed_revisions_contract!` for one that is a
//! `DeploymentStore`.

use weft_domain::{AgentReport, Removed, Revision, RevisionStatus, Standing, Timestamp};
use weft_ports::{
    DeploymentStore, DeploymentStoreError, InService, KeyId, KeyedRevisions, KeyedServers, ServerOnKey,
    ServerStore,
};

use crate::deployment_store::{project as prj, rev, revision};
use crate::server_store::{ours, server, team};

fn key(id: &str) -> KeyId {
    KeyId::parse(id).unwrap()
}

async fn calls_in(store: &impl ServerStore, id: &str, team_id: &str) {
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&server(id), &team(team_id), &report, Timestamp::from_millis(1)).await.unwrap());
}

fn off(pairs: &[(&str, &str)]) -> Vec<ServerOnKey> {
    pairs.iter().map(|(id, team_id)| ServerOnKey { server: server(id), team: team(team_id) }).collect()
}

/// Each server's key is recorded in place of the one before, and the servers off a key are those recorded under
/// another and those with none recorded, every team's, by id.
pub async fn lists_the_servers_not_yet_on_a_key(store: &(impl ServerStore + KeyedServers)) {
    calls_in(store, "srv_2", "team_a").await;
    calls_in(store, "srv_1", "team_a").await;
    calls_in(store, "srv_3", "team_b").await;
    assert_eq!(
        store.servers_off(&key("new")).await.unwrap(),
        off(&[("srv_1", "team_a"), ("srv_2", "team_a"), ("srv_3", "team_b")])
    );
    assert!(store.key_server(&server("srv_1"), &key("new")).await.unwrap());
    assert!(store.key_server(&server("srv_2"), &key("old")).await.unwrap());
    assert_eq!(
        store.servers_off(&key("new")).await.unwrap(),
        off(&[("srv_2", "team_a"), ("srv_3", "team_b")])
    );
    assert_eq!(
        store.servers_off(&key("old")).await.unwrap(),
        off(&[("srv_1", "team_a"), ("srv_3", "team_b")])
    );
    assert!(store.key_server(&server("srv_2"), &key("new")).await.unwrap(), "in place of the one before");
    assert!(store.key_server(&server("srv_2"), &key("new")).await.unwrap(), "the same key again");
    assert_eq!(store.servers_off(&key("new")).await.unwrap(), off(&[("srv_3", "team_b")]));
}

/// A server whose agent never called in has no record to keep a key in, and a retired one reaches nothing with any
/// key, so neither is a server a rotation has still to reach; one that is offline but not retired is.
pub async fn leaves_out_a_server_with_no_record_or_retired(store: &(impl ServerStore + KeyedServers)) {
    assert!(!store.key_server(&server("srv_9"), &key("new")).await.unwrap(), "no record");
    calls_in(store, "srv_1", "team_a").await;
    calls_in(store, "srv_2", "team_a").await;
    assert!(store.bury(&server("srv_8"), &ours(), Timestamp::from_millis(2)).await.unwrap());
    assert!(store.stand(&server("srv_2"), Standing::Active, Standing::Draining, true).await.unwrap());
    assert!(store.retire(&server("srv_2")).await.unwrap());
    assert!(store.key_server(&server("srv_8"), &key("old")).await.unwrap(), "a buried server has a record");
    assert_eq!(store.servers_off(&key("new")).await.unwrap(), off(&[("srv_1", "team_a")]));
}

fn on(project: &str, id: &str) -> InService {
    InService { project: prj(project), revision: rev(id) }
}

async fn promote(store: &impl DeploymentStore, project: &str, id: &str) {
    let p = prj(project);
    let read = store.alias(&p).await.unwrap();
    let mut alias = read.clone();
    alias.promote(&rev(id), RevisionStatus::Ready, read.version()).unwrap();
    store.save_alias(&p, &alias, read.version()).await.unwrap();
}

async fn keyed(store: &impl KeyedRevisions, project: &str, id: &str, with: &str) {
    let (p, r) = (prj(project), rev(id));
    store.key_revision(&p, &r, &key(with)).await.unwrap();
}

/// A revision's key is recorded in place of the one before and read back; one never recorded reads as none.
pub async fn keeps_the_key_a_revisions_app_was_given(store: &(impl DeploymentStore + KeyedRevisions)) {
    let (p, r) = (prj("prj_a"), rev("rev_1"));
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Building, 1)).await.unwrap();
    assert_eq!(store.revision_key(&p, &r).await.unwrap(), None, "built before keys were recorded");
    keyed(store, "prj_a", "rev_1", "old").await;
    keyed(store, "prj_a", "rev_1", "new").await;
    assert_eq!(store.revision_key(&p, &r).await.unwrap(), Some(key("new")), "in place of the one before");
    let unknown = rev("rev_9");
    assert_eq!(
        store.key_revision(&p, &unknown, &key("new")).await,
        Err(DeploymentStoreError::UnknownRevision(unknown.clone()))
    );
    let elsewhere = prj("prj_b");
    assert_eq!(
        store.key_revision(&elsewhere, &r, &key("old")).await,
        Err(DeploymentStoreError::UnknownRevision(r.clone())),
        "a revision is keyed only as its own project's"
    );
    assert_eq!(store.revision_key(&elsewhere, &r).await.unwrap(), None);
    assert_eq!(store.revision_key(&p, &r).await.unwrap(), Some(key("new")));
}

/// Two projects' revisions: prj_a's production serves rev_1, and its branches' newest ready are rev_3 (main) and rev_2
/// (a feature, whose rev_4 failed), rev_5 still builds; prj_b's production serves rev_6, and its newest is rev_7.
async fn two_projects(store: &impl DeploymentStore) {
    let feature = |id: &str, status, at| Revision {
        branch: "feature/login".to_owned(),
        environment: weft_domain::EnvTarget::Preview,
        ..revision(id, "prj_a", status, at)
    };
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    store.add_revision(feature("rev_2", RevisionStatus::Ready, 2)).await.unwrap();
    store.add_revision(revision("rev_3", "prj_a", RevisionStatus::Ready, 3)).await.unwrap();
    store.add_revision(feature("rev_4", RevisionStatus::Failed, 4)).await.unwrap();
    store.add_revision(revision("rev_5", "prj_a", RevisionStatus::Building, 5)).await.unwrap();
    store.add_revision(revision("rev_6", "prj_b", RevisionStatus::Ready, 6)).await.unwrap();
    store.add_revision(revision("rev_7", "prj_b", RevisionStatus::Ready, 7)).await.unwrap();
    promote(store, "prj_a", "rev_1").await;
    promote(store, "prj_b", "rev_6").await;
}

/// The deployments in service are the revision each production serves and each branch's newest ready one, every
/// project's: those not on the key are listed, by project then revision, whether recorded under another or not at all.
/// An older ready revision, a failed one, one still building, a removed one or production's build of a promoted preview
/// that production does not serve is not in service, whatever its key.
pub async fn lists_the_deployments_in_service_not_yet_on_a_key(
    store: &(impl DeploymentStore + KeyedRevisions),
) {
    two_projects(store).await;
    let every =
        [("prj_a", "rev_1"), ("prj_a", "rev_2"), ("prj_a", "rev_3"), ("prj_b", "rev_6"), ("prj_b", "rev_7")];
    let every: Vec<InService> = every.iter().map(|(project, id)| on(project, id)).collect();
    assert_eq!(store.in_service_off(&key("new")).await.unwrap(), every, "none recorded");
    let keys = [("rev_1", "new"), ("rev_3", "new"), ("rev_4", "old"), ("rev_5", "old")];
    for (id, with) in keys {
        keyed(store, "prj_a", id, with).await;
    }
    keyed(store, "prj_b", "rev_7", "new").await;
    keyed(store, "prj_b", "rev_6", "old").await;
    assert_eq!(
        store.in_service_off(&key("new")).await.unwrap(),
        [on("prj_a", "rev_2"), on("prj_b", "rev_6")]
    );
    assert_eq!(
        store.in_service_off(&key("old")).await.unwrap(),
        [on("prj_a", "rev_1"), on("prj_a", "rev_2"), on("prj_a", "rev_3"), on("prj_b", "rev_7")]
    );
    promote(store, "prj_b", "rev_7").await;
    assert_eq!(
        store.in_service_off(&key("new")).await.unwrap(),
        [on("prj_a", "rev_2")],
        "production no longer serves rev_6, and it is not its branch's newest"
    );
    // Built as production's of a promoted preview, and never live; and a branch whose deployments are removed.
    let of_a_preview = Revision {
        promoted_from: Some(rev("rev_2")),
        ..revision("rev_8", "prj_b", RevisionStatus::Ready, 8)
    };
    store.add_revision(of_a_preview).await.unwrap();
    let removed = Removed { at: Timestamp::from_millis(9), by: "ada".to_owned() };
    store.remove_branch(&prj("prj_a"), "feature/login", None, removed).await.unwrap();
    assert_eq!(store.in_service_off(&key("new")).await.unwrap(), [], "no routing table names either");
}

#[macro_export]
macro_rules! keyed_servers_contract {
    (async $make:expr, $run:path) => {
        mod keyed_servers_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(keyed; async $make, $run; lists_the_servers_not_yet_on_a_key,
                leaves_out_a_server_with_no_record_or_retired);
        }
    };
    ($make:expr) => {
        mod keyed_servers_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(keyed; sync $make; lists_the_servers_not_yet_on_a_key,
                leaves_out_a_server_with_no_record_or_retired);
        }
    };
}

#[macro_export]
macro_rules! keyed_revisions_contract {
    (async $make:expr, $run:path) => {
        mod keyed_revisions_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(keyed; async $make, $run; keeps_the_key_a_revisions_app_was_given,
                lists_the_deployments_in_service_not_yet_on_a_key);
        }
    };
    ($make:expr) => {
        mod keyed_revisions_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(keyed; sync $make; keeps_the_key_a_revisions_app_was_given,
                lists_the_deployments_in_service_not_yet_on_a_key);
        }
    };
}
