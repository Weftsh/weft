//! What requests write for a project as it is deleted (decision 0193, `specs/tla/GoneProject.tla`): whichever of the two
//! is first, no placement, move or spread is there once both are over.

use weft_domain::{ProjectId, ProjectSlug, TeamId, Timestamp};
use weft_ports::{MoveStore, ServerStore, SpreadStore};
use weft_testkit::gone_projects::{
    booking, placement, servers, spreading, writes_nothing_for_a_deleted_project,
};

use super::failover::waiting_on_a_lock;
use super::tests_project_deletion::project;
use super::{PgStores, fresh, run};
use crate::project_deletion::Deletion;

const NOW: Timestamp = Timestamp::from_millis(1_800_000_000_000);

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

async fn delete_shop(stores: &PgStores) -> Deletion {
    stores.delete_project(&TeamId::first(), &ProjectSlug::parse("shop").unwrap(), NOW).await.unwrap()
}

/// How many placements, moves and spreads there are.
async fn rows(stores: &PgStores) -> (usize, usize, usize) {
    let (placements, moves) = (stores.placements().await.unwrap(), stores.moving().await.unwrap());
    (placements.len(), moves.len(), stores.spreads().await.unwrap().len())
}

/// How many statements wait for a lock another transaction holds.
async fn waiting(stores: &PgStores) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(&stores.pool)
    .await
    .unwrap()
}

#[derive(Debug, Clone, Copy)]
enum Late {
    Claim,
    Booking,
    Spread,
}

/// Whether the store wrote what `late` asks of it for shop.
async fn asked(stores: &PgStores, late: Late) -> bool {
    match late {
        Late::Claim => stores.place(placement(&shop())).await.unwrap().is_some(),
        Late::Booking => stores.book(booking(&shop())).await.unwrap(),
        Late::Spread => stores.spread(spreading(&shop()), Timestamp::from_millis(50)).await.unwrap(),
    }
}

#[test]
fn writes_nothing_for_a_project_deleted_before() {
    run(async {
        let (stores, ()) = fresh().await;
        project(&stores, "prj_shop", "shop").await;
        project(&stores, "prj_blog", "blog").await;
        assert_eq!(delete_shop(&stores).await, Deletion::Gone { domains: vec![] });
        let blog = ProjectId::parse("prj_blog").unwrap();
        writes_nothing_for_a_deleted_project(&stores, &shop(), &blog).await;
    });
}

/// The deletion has deleted shop's placement, moves and spreads, and stops at a share link the test holds, before it
/// commits: nobody else sees any of it yet.
#[test]
fn what_is_asked_while_a_project_is_deleted_is_written_for_nobody() {
    for late in [Late::Claim, Late::Booking, Late::Spread] {
        run(async {
            let (stores, ()) = fresh().await;
            project(&stores, "prj_shop", "shop").await;
            servers(&stores).await;
            if !matches!(late, Late::Claim) {
                stores.place(placement(&shop())).await.unwrap().unwrap();
            }
            sqlx::query(
                "INSERT INTO share_links (id, project, branch, made_by, made_at, expires_at) \
                 VALUES ('shl_1', 'prj_shop', 'main', 'octocat', 1, 2)",
            )
            .execute(&stores.pool)
            .await
            .unwrap();
            let mut holds = stores.pool.begin().await.unwrap();
            sqlx::query("SELECT 1 FROM share_links FOR UPDATE").execute(&mut *holds).await.unwrap();
            let deleting = tokio::spawn({
                let stores = stores.clone();
                async move { delete_shop(&stores).await }
            });
            while !waiting_on_a_lock(&stores).await {
                tokio::task::yield_now().await;
            }
            let asking = tokio::spawn({
                let stores = stores.clone();
                async move { asked(&stores, late).await }
            });
            while !asking.is_finished() && waiting(&stores).await < 2 {
                tokio::task::yield_now().await;
            }
            holds.commit().await.unwrap();
            assert_eq!(deleting.await.unwrap(), Deletion::Gone { domains: vec![] });
            assert!(!asking.await.unwrap(), "{late:?}: shop is gone");
            assert_eq!(rows(&stores).await, (0, 0, 0), "{late:?}");
        });
    }
}

/// The claim is first, and waits for the pool's lock: the deletion waits for the claim, and takes what it wrote.
#[test]
fn a_project_placed_as_its_deletion_begins_is_deleted_with_its_placement() {
    run(async {
        let (stores, ()) = fresh().await;
        project(&stores, "prj_shop", "shop").await;
        servers(&stores).await;
        let pool = crate::pool::locked(&stores).await.unwrap();
        let placing = tokio::spawn({
            let stores = stores.clone();
            async move { asked(&stores, Late::Claim).await }
        });
        while !waiting_on_a_lock(&stores).await {
            tokio::task::yield_now().await;
        }
        let deleting = tokio::spawn({
            let stores = stores.clone();
            async move { delete_shop(&stores).await }
        });
        while !deleting.is_finished() && waiting(&stores).await < 2 {
            tokio::task::yield_now().await;
        }
        pool.commit().await.unwrap();
        assert!(placing.await.unwrap(), "shop was there when it was asked for");
        assert_eq!(deleting.await.unwrap(), Deletion::Gone { domains: vec![] });
        assert_eq!(rows(&stores).await, (0, 0, 0));
    });
}
