//! The removals that wait for deleted branches on a real database (decision 0258, `specs/tla/PreviewRemoval.tla`): beside
//! pushes and other control planes at once.

use weft_domain::{ProjectId, Removed, Revision, RevisionId, RevisionStatus, Timestamp};
use weft_ports::{DeletedBranches, DeploymentStore};

use super::failover::waiting_on_a_lock;
use super::{PgStores, fresh, run};

/// Branches deployed as a test begins.
const BRANCHES: usize = 40;
const DUE: Timestamp = Timestamp::from_millis(10);

fn shop() -> ProjectId {
    ProjectId::parse("prj_a").unwrap()
}

fn branch(n: usize) -> String {
    format!("feature/{n}")
}

fn deployed(id: &str, branch: &str) -> Revision {
    let made = weft_testkit::deployment_store::revision(id, "prj_a", RevisionStatus::Ready, 1);
    Revision { branch: branch.to_owned(), ..made }
}

fn by_github() -> Removed {
    Removed { at: DUE, by: "github".to_owned() }
}

/// A database with the project [`shop`], whose production branch is `main`.
async fn with_shop() -> PgStores {
    let (stores, ()) = fresh().await;
    super::tests_project_deletion::project(&stores, "prj_a", "shop").await;
    stores
}

/// "called-off-once": whichever is first, no removal is left that waits for an older deployment than the push's.
#[test]
fn a_deletion_beside_a_push_or_a_changed_variable_waits_for_the_newest_or_not_at_all() {
    run(async {
        let stores = with_shop().await;
        let mut tasks = Vec::new();
        for n in 0..BRANCHES {
            stores.add_revision(deployed(&format!("rev_{n}_old"), &branch(n))).await.unwrap();
        }
        for n in 0..BRANCHES {
            let (deletes, adds) = (stores.clone(), stores.clone());
            tasks.push(tokio::spawn(async move {
                deletes.branch_deleted(&shop(), &branch(n), DUE).await.unwrap();
            }));
            tasks.push(tokio::spawn(async move {
                let new = deployed(&format!("rev_{n}_new"), &branch(n));
                if n % 2 == 0 {
                    adds.add_pushed(new).await.unwrap();
                } else {
                    adds.add_unless_waiting(new).await.unwrap();
                }
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        let stale: Vec<(String, String)> = sqlx::query_as(
            "SELECT w.branch, w.newest FROM preview_removals w JOIN revisions named ON named.id = w.newest \
             JOIN revisions later ON later.branch = w.branch AND later.seq > named.seq",
        )
        .fetch_all(&stores.pool)
        .await
        .unwrap();
        assert_eq!(stale, [], "each would leave the newest there for good");
    });
}

#[test]
fn control_planes_that_look_at_once_remove_a_preview_once() {
    run(async {
        let stores = with_shop().await;
        stores.add_revision(deployed("rev_1", "feature/x")).await.unwrap();
        stores.branch_deleted(&shop(), "feature/x", DUE).await.unwrap();
        let looks: Vec<_> = (0..8)
            .map(|_| {
                let stores = stores.clone();
                tokio::spawn(
                    async move { stores.remove_due(&shop(), "feature/x", by_github()).await.unwrap() },
                )
            })
            .collect();
        let mut removed = Vec::new();
        for look in looks {
            removed.extend(look.await.unwrap());
        }
        assert_eq!(removed, [RevisionId::parse("rev_1").unwrap()]);
        assert_eq!(stores.alias(&shop()).await.unwrap().version(), 1);
    });
}

/// It stops between the removal it took and the alias it moves on, which another holds here.
#[test]
fn a_control_plane_that_stops_half_way_leaves_it_all_for_the_next_look() {
    run(async {
        let stores = with_shop().await;
        stores.add_revision(deployed("rev_1", "feature/x")).await.unwrap();
        stores.branch_deleted(&shop(), "feature/x", DUE).await.unwrap();
        sqlx::query("INSERT INTO aliases (project, previous, keep, version) VALUES ('prj_a', '{}', 3, 1)")
            .execute(&stores.pool)
            .await
            .unwrap();
        let mut holds = stores.pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM aliases WHERE project = 'prj_a' FOR UPDATE")
            .execute(&mut *holds)
            .await
            .unwrap();
        let look = tokio::spawn({
            let stores = stores.clone();
            async move { stores.remove_due(&shop(), "feature/x", by_github()).await }
        });
        while !waiting_on_a_lock(&stores).await {
            assert!(!look.is_finished());
            tokio::task::yield_now().await;
        }
        look.abort();
        assert!(look.await.unwrap_err().is_cancelled());
        holds.commit().await.unwrap();
        assert_eq!(stores.due_removals(DUE).await.unwrap(), [(shop(), "feature/x".to_owned())]);
        assert_eq!(stores.remove_due(&shop(), "feature/x", by_github()).await.unwrap().len(), 1);
    });
}

/// Whoever called read the project a moment before its production branch changed.
#[test]
fn takes_nothing_of_what_became_the_production_branch_meanwhile() {
    run(async {
        let stores = with_shop().await;
        stores.add_revision(deployed("rev_1", "main")).await.unwrap();
        stores.branch_deleted(&shop(), "main", DUE).await.unwrap();
        assert!(stores.remove_due(&shop(), "main", by_github()).await.unwrap().is_empty());
        assert_eq!(stores.revisions(&shop()).await.unwrap()[0].removed, None);
    });
}
