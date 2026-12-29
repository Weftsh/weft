//! A delete beside its server's retirement, each interleaving forced from a second connection: whichever is first, a retired
//! server has nothing left to remove (`NoneOnARetiredServer` in `specs/tla/ServiceRuns.tla`).

use weft_domain::marketplace::{MarketplaceName, MarketplaceService};
use weft_domain::{AgentReport, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{GoneServices, MarketplaceStore, ServerStore};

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

/// `shop-db` on a draining `srv_1`, with nothing else there.
async fn draining() -> (PgStores, MarketplaceService) {
    let (stores, ()) = fresh().await;
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.9", None) };
    stores.seen(&on(), &team(), &report, Timestamp::from_millis(1)).await.unwrap();
    let service = weft_testkit::marketplace_store::service("team_a", "shop-db", "svc_a");
    let service = MarketplaceService { server: Some(on()), ..service };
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
        let deleting = tokio::spawn(async move { of.delete(&team(), &name).await });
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
