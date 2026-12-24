//! Removing a branch's deployments on a real database (decision 0258, `specs/tla/PreviewRemoval.tla`): beside others
//! who write at once, beside a control plane of the release before, and read from an index when many are removed.

use std::collections::BTreeSet;

use weft_domain::{ProjectId, Removed, Revision, RevisionId, RevisionStatus, Timestamp};
use weft_ports::DeploymentStore;

use super::failover::waiting_on_a_lock;
use super::{PgStores, fresh, run};
use crate::deployments::ROUTED;

fn shop() -> ProjectId {
    ProjectId::parse("prj_a").unwrap()
}

/// A ready deployment of `main` of [`shop`].
fn ready(n: usize) -> Revision {
    weft_testkit::deployment_store::revision(&format!("rev_{n}"), "prj_a", RevisionStatus::Ready, 1)
}

fn by(who: &str) -> Removed {
    Removed { at: Timestamp::from_millis(9), by: who.to_owned() }
}

async fn routed(stores: &PgStores) -> Vec<String> {
    let routed = stores.routed(&[shop()]).await.unwrap().remove(0);
    routed.ready.iter().map(|r| r.id.to_string()).collect()
}

#[test]
fn removals_beside_deploys_mark_each_deployment_once_and_lose_none() {
    run(async {
        const DEPLOYS: usize = 40;
        let (stores, ()) = fresh().await;
        let deploys = (0..DEPLOYS).map(|n| {
            let stores = stores.clone();
            tokio::spawn(async move {
                stores.add_revision(ready(n)).await.unwrap();
                Vec::new()
            })
        });
        let removals = (0..DEPLOYS).map(|n| {
            let stores = stores.clone();
            tokio::spawn(async move {
                let newest = RevisionId::parse(&format!("rev_{n}")).unwrap();
                let there = stores.revision(&shop(), &newest).await.unwrap().map(|r| r.id);
                stores.remove_branch(&shop(), "main", there.as_ref(), by(&format!("p{n}"))).await.unwrap()
            })
        });
        let tasks: Vec<_> = deploys.zip(removals).flat_map(|(deploy, removal)| [deploy, removal]).collect();
        let (mut marked, mut moved) = (Vec::new(), 0);
        for task in tasks {
            let by_this = task.await.unwrap();
            moved += u64::from(!by_this.is_empty());
            marked.extend(by_this);
        }
        let all = stores.revisions(&shop()).await.unwrap();
        assert_eq!(all.len(), DEPLOYS, "none is lost");
        let removed: BTreeSet<_> = all.iter().filter(|r| r.removed.is_some()).map(|r| r.id.clone()).collect();
        assert_eq!(marked.len(), removed.len(), "each is told by the one removal that marked it");
        assert_eq!(marked.into_iter().collect::<BTreeSet<_>>(), removed);
        assert_eq!(stores.alias(&shop()).await.unwrap().version(), moved, "each moved the alias on");
    });
}

/// The deployment is written before the removal and seen after it: one made after it, which nobody asked to remove.
#[test]
fn a_deployment_half_written_as_its_branch_is_removed_is_made_after_it() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.add_revision(ready(1)).await.unwrap();
        let mut deploy = stores.pool.begin().await.unwrap();
        sqlx::query(OF_THE_RELEASE_BEFORE).bind("rev_2").execute(&mut *deploy).await.unwrap();
        let marked = stores.remove_branch(&shop(), "main", None, by("ada")).await.unwrap();
        assert_eq!(marked, [ready(1).id]);
        assert_eq!(routed(&stores).await, [""; 0]);
        deploy.commit().await.unwrap();
        assert_eq!(routed(&stores).await, ["rev_2"]);
    });
}

/// A promote is written while the removal is half-way: the removal waits for it, and keeps what it wrote.
#[test]
fn a_removal_keeps_what_a_promote_beside_it_wrote() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.add_revision(ready(1)).await.unwrap();
        let mut promote = stores.pool.begin().await.unwrap();
        sqlx::query("INSERT INTO aliases (project, current, previous, keep, version) VALUES ('prj_a', 'rev_1', '{}', 3, 1)")
            .execute(&mut *promote)
            .await
            .unwrap();
        let removing = tokio::spawn({
            let stores = stores.clone();
            async move { stores.remove_branch(&shop(), "main", None, by("ada")).await.unwrap() }
        });
        while !removing.is_finished() && !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        promote.commit().await.unwrap();
        assert_eq!(removing.await.unwrap(), [ready(1).id]);
        let alias = stores.alias(&shop()).await.unwrap();
        assert_eq!((alias.current(), alias.keep(), alias.version()), (Some(&ready(1).id), 3, 2));
    });
}

/// How a control plane of the release before writes a deployment, naming no column it does not know.
const OF_THE_RELEASE_BEFORE: &str = "INSERT INTO revisions (id, project, branch, status, warnings, created_at, environment) \
     VALUES ($1, 'prj_a', 'main', 'ready', '{}', 1, 'production')";

/// During a deploy both write to one database: the older one reads what was removed, and what it writes is not.
#[test]
fn a_control_plane_of_the_release_before_goes_on_beside_a_removal() {
    run(async {
        let (stores, ()) = fresh().await;
        stores.add_revision(ready(1)).await.unwrap();
        stores.remove_branch(&shop(), "main", None, by("ada")).await.unwrap();
        let older: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM (SELECT DISTINCT ON (project, branch) * FROM revisions WHERE project = ANY($1) \
             AND status = 'ready' AND promoted_from IS NULL ORDER BY project, branch, seq DESC) newest ORDER BY seq DESC",
        )
        .bind(vec!["prj_a"])
        .fetch_all(&stores.pool)
        .await
        .unwrap();
        assert_eq!(older, ["rev_1"], "it may name it until it stops");
        assert_eq!(routed(&stores).await, [""; 0]);
        sqlx::query(OF_THE_RELEASE_BEFORE).bind("rev_2").execute(&stores.pool).await.unwrap();
        let written = stores.revision(&shop(), &ready(2).id).await.unwrap().unwrap();
        assert_eq!(written.removed, None);
        assert_eq!(routed(&stores).await, ["rev_2"]);
    });
}

#[test]
fn reads_what_is_routed_from_an_index_that_holds_nothing_removed() {
    run(async {
        let (stores, ()) = fresh().await;
        // 200 projects of 100 deployments each, all but the newest of each removed.
        for statement in [
            "INSERT INTO revisions (id, project, branch, status, created_at, environment, removed_at, removed_by) \
             SELECT 'rev_' || p || '_' || n, 'prj_' || p, 'b' || n, 'ready', 1, 'preview', \
             CASE WHEN n < 100 THEN 1 END, CASE WHEN n < 100 THEN 'ada' END \
             FROM generate_series(1, 200) p, generate_series(1, 100) n",
            "ANALYZE revisions",
        ] {
            sqlx::query(statement).execute(&stores.pool).await.unwrap();
        }
        let plan: Vec<String> =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("EXPLAIN (ANALYZE, BUFFERS) {ROUTED}")))
                .bind(vec!["prj_1", "prj_2"])
                .fetch_all(&stores.pool)
                .await
                .unwrap();
        assert!(plan.iter().any(|line| line.contains("revisions_routed_by_branch")), "{plan:#?}");
        assert!(!plan.iter().any(|line| line.contains("Rows Removed by Filter")), "{plan:#?}");
    });
}
