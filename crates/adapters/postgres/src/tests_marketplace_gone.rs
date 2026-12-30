//! A delete beside its server's retirement, each interleaving forced from a second connection: whichever is first, a retired
//! server has nothing left to remove (`NoneOnARetiredServer` in `specs/tla/ServiceRuns.tla`). And a service placed on a server
//! as that is removed: one of the two happens.

use weft_domain::marketplace::{MarketplaceName, MarketplaceService};
use weft_domain::{AgentReport, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{GoneServices, MarketplaceStore, MarketplaceStoreError, ServerStore};

use crate::PgStores;
use crate::marketplace_gone::remember;
use crate::tests::{fresh, run};
use crate::tests_waiting::until_waiting;

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn on() -> ServerId {
    ServerId::parse("srv_1").unwrap()
}

/// An empty `srv_1`, and `shop-db`, which is to go there.
async fn before() -> (PgStores, MarketplaceService) {
    let (stores, ()) = fresh().await;
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.9", None) };
    stores.seen(&on(), &team(), &report, Timestamp::from_millis(1)).await.unwrap();
    let service = weft_testkit::marketplace_store::service("team_a", "shop-db", "svc_a");
    (stores, MarketplaceService { server: Some(on()), ..service })
}

/// `shop-db` on a draining `srv_1`, with nothing else there.
async fn draining() -> (PgStores, MarketplaceService) {
    let (stores, service) = before().await;
    stores.create(service.clone()).await.unwrap();
    assert!(stores.stand(&on(), Standing::Active, Standing::Draining, false).await.unwrap());
    (stores, service)
}

#[test]
fn a_delete_that_waits_for_the_retirement_remembers_nothing() {
    run(async {
        let (stores, _) = draining().await;
        let mut retiring = stores.pool.begin().await.unwrap();
        let retired = "UPDATE servers SET standing = 'retired' WHERE id = 'srv_1'";
        sqlx::query(retired).execute(&mut *retiring).await.unwrap();
        let of = stores.clone();
        let name = MarketplaceName::parse("shop-db").unwrap();
        let deleting = tokio::spawn(async move { of.delete(&team(), &name, weft_ports::Deletes::Any).await });
        until_waiting(&stores, 1, &deleting).await;
        retiring.commit().await.unwrap();
        assert!(deleting.await.unwrap().unwrap().is_some());
        assert_eq!(stores.to_remove(&team(), &on()).await.unwrap(), []);
    });
}

#[test]
fn a_retirement_that_waits_for_the_delete_forgets_what_it_remembered() {
    run(async {
        let (stores, service) = draining().await;
        let mut deleting = stores.pool.begin().await.unwrap();
        sqlx::query("DELETE FROM marketplace_services WHERE id = 'svc_a'")
            .execute(&mut *deleting)
            .await
            .unwrap();
        remember(&mut deleting, &service).await.unwrap();
        let of = stores.clone();
        let retiring = tokio::spawn(async move { of.retire(&on()).await });
        until_waiting(&stores, 1, &retiring).await;
        deleting.commit().await.unwrap();
        assert!(retiring.await.unwrap().unwrap());
        assert_eq!(stores.to_remove(&team(), &on()).await.unwrap(), []);
    });
}

/// `must-fail-looked`: each first once, the other waiting for the pool's lock behind it.
#[test]
fn a_service_is_placed_on_a_server_or_the_server_is_removed_and_never_both() {
    run(async {
        for placed_first in [true, false] {
            let (stores, service) = before().await;
            let held = crate::pool::locked(&stores).await.unwrap();
            let (places, removes) = (stores.clone(), stores.clone());
            let place = async move { places.create(service).await };
            let remove = async move {
                assert!(removes.stand(&on(), Standing::Active, Standing::Draining, false).await.unwrap());
                removes.retire(&on()).await.unwrap()
            };
            let (placing, removing) = if placed_first {
                let placing = tokio::spawn(place);
                until_waiting(&stores, 1, &placing).await;
                (placing, tokio::spawn(remove))
            } else {
                let removing = tokio::spawn(remove);
                until_waiting(&stores, 1, &removing).await;
                (tokio::spawn(place), removing)
            };
            until_waiting(&stores, 2, &placing).await;
            held.commit().await.unwrap();
            let (placed, removed) = (placing.await.unwrap(), removing.await.unwrap());
            assert_eq!((placed.is_ok(), removed), (placed_first, !placed_first), "{placed:?}");
            assert!(
                placed_first || matches!(placed, Err(MarketplaceStoreError::ServerStands(_))),
                "{placed:?}"
            );
        }
    });
}
