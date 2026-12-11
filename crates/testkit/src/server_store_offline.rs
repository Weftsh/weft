//! The `ServerStore` contract's cases on what a server's team was last told of it (decisions 0074 and 0177,
//! `specs/tla/ServerOffline.tla`).

use weft_domain::{AgentReport, ServerRecord, Standing, Timestamp};
use weft_ports::ServerStore;

use super::{ours, server};

async fn called(store: &impl ServerStore, id: &str, at: u64) {
    let report = AgentReport::new("0.1.0", Some(2048));
    assert!(store.seen(&server(id), &ours(), &report, Timestamp::from_millis(at)).await.unwrap());
}

async fn record(store: &impl ServerStore, id: &str) -> ServerRecord {
    store.list(&ours()).await.unwrap().into_iter().find(|r| r.id == server(id)).unwrap()
}

/// Going offline is told once, judged against the last call the store holds, and an agent's call never changes
/// what the team was told.
pub async fn tells_a_team_once_its_server_goes_offline(store: &impl ServerStore) {
    let at = Timestamp::from_millis;
    called(store, "srv_1", 10_000).await;
    assert_eq!(record(store, "srv_1").await.offline_since, None, "a new server is online");
    assert_eq!(
        store.went_offline(&server("srv_1"), at(9_999)).await.unwrap(),
        None,
        "it called after the cutoff"
    );
    assert_eq!(store.came_back(&server("srv_1"), at(0)).await.unwrap(), None, "it was never told offline");
    assert_eq!(store.went_offline(&server("srv_1"), at(70_000)).await.unwrap(), Some(at(10_000)));
    assert_eq!(store.went_offline(&server("srv_1"), at(80_000)).await.unwrap(), None, "told once");
    called(store, "srv_1", 90_000).await;
    assert_eq!(record(store, "srv_1").await.offline_since, Some(at(10_000)), "a call leaves what was told");
    assert_eq!(store.went_offline(&server("srv_none"), at(150_000)).await.unwrap(), None, "no such server");
}

/// Coming back is told once, only once its agent has called after the cutoff, and a server back online can be
/// told offline again.
pub async fn tells_a_team_once_its_server_is_back(store: &impl ServerStore) {
    let at = Timestamp::from_millis;
    called(store, "srv_1", 10_000).await;
    assert_eq!(store.went_offline(&server("srv_1"), at(70_000)).await.unwrap(), Some(at(10_000)));
    called(store, "srv_1", 90_000).await;
    assert_eq!(
        store.came_back(&server("srv_1"), at(90_000)).await.unwrap(),
        None,
        "no call after the cutoff"
    );
    assert_eq!(store.came_back(&server("srv_1"), at(30_000)).await.unwrap(), Some(at(10_000)));
    assert_eq!(store.came_back(&server("srv_1"), at(30_000)).await.unwrap(), None, "told once");
    assert_eq!(record(store, "srv_1").await.offline_since, None);
    assert_eq!(
        store.went_offline(&server("srv_1"), at(150_000)).await.unwrap(),
        Some(at(90_000)),
        "and again"
    );
}

/// A retired server is out of the pool: its going quiet is never told, whether it was buried before its agent
/// called or retired after draining.
pub async fn never_tells_a_team_its_retired_server_went_offline(store: &impl ServerStore) {
    let far = Timestamp::from_millis(10_000_000);
    assert!(store.bury(&server("srv_9"), &ours(), Timestamp::from_millis(5)).await.unwrap());
    assert_eq!(store.went_offline(&server("srv_9"), far).await.unwrap(), None);
    called(store, "srv_1", 10).await;
    called(store, "srv_2", 10).await;
    assert!(store.stand(&server("srv_2"), Standing::Active, Standing::Draining, true).await.unwrap());
    assert!(store.retire(&server("srv_2")).await.unwrap());
    assert_eq!(store.went_offline(&server("srv_2"), far).await.unwrap(), None);
    assert_eq!(store.went_offline(&server("srv_1"), far).await.unwrap(), Some(Timestamp::from_millis(10)));
}

/// A failover that moved the server's apps tells its team it went offline then: the call its failure was judged by is
/// kept, whatever its agent has done since; once, and never of a retired server (decision 0177).
pub async fn tells_a_team_once_its_failed_server_went_offline(store: &impl ServerStore) {
    let at = Timestamp::from_millis;
    called(store, "srv_1", 10_000).await;
    called(store, "srv_1", 45_000).await;
    assert_eq!(
        store.failed(&server("srv_1"), at(10_000)).await.unwrap(),
        Some(at(10_000)),
        "it called since"
    );
    assert_eq!(store.failed(&server("srv_1"), at(10_000)).await.unwrap(), None, "told once");
    assert_eq!(
        store.went_offline(&server("srv_1"), at(150_000)).await.unwrap(),
        None,
        "and no look tells it again"
    );
    assert_eq!(record(store, "srv_1").await.offline_since, Some(at(10_000)));
    assert!(store.bury(&server("srv_9"), &ours(), at(5)).await.unwrap());
    assert_eq!(store.failed(&server("srv_9"), at(5)).await.unwrap(), None, "retired");
    assert_eq!(store.failed(&server("srv_none"), at(5)).await.unwrap(), None, "no such server");
}

/// A server told offline is back only once its agent has called since the call it was told offline after: a failover
/// tells it before its minute is up, and the minute alone says nothing (`ServerOfflineMC.must-fail-minute.cfg`).
pub async fn never_tells_a_team_its_server_is_back_before_it_calls_again(store: &impl ServerStore) {
    let at = Timestamp::from_millis;
    called(store, "srv_1", 10_000).await;
    assert_eq!(store.failed(&server("srv_1"), at(10_000)).await.unwrap(), Some(at(10_000)));
    assert_eq!(store.came_back(&server("srv_1"), at(0)).await.unwrap(), None, "it has not called since");
    called(store, "srv_1", 50_000).await;
    assert_eq!(store.came_back(&server("srv_1"), at(0)).await.unwrap(), Some(at(10_000)));
    assert_eq!(record(store, "srv_1").await.offline_since, None);
}
