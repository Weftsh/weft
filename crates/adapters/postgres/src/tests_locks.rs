//! Teams' locks and the stores' own connections, with more requests at once than there are connections.

use std::time::Duration;

use weft_domain::TeamId;
use weft_ports::EdgeStore;
use weft_testkit::time_that_ran::Limit;

use crate::PgStores;
use crate::tests::{database_url, fresh, on_one_thread, smallest};

/// Longer than any answer here takes, and far shorter than a call waits for a connection before it is refused.
const SOON: Duration = Duration::from_secs(3);

/// Ten requests for one team wait for its lock while the one that holds it reads the database, as each holder does.
/// Were the lock held on the stores' own connections, the ten would hold every one of them, and the holder and every
/// other team would wait on them for good.
#[test]
fn those_waiting_for_a_teams_lock_never_take_the_connections_its_holder_and_the_others_need() {
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let stores = PgStores::connect_sharing(&database_url(&stores), smallest()).await.unwrap();
        let (team, other) = (TeamId::parse("team_a").unwrap(), TeamId::parse("team_b").unwrap());
        let held = stores.lock_edge(&team).await.unwrap();
        let waiting: Vec<_> = (0..10)
            .map(|_| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(async move {
                    let held = stores.lock_edge(&team).await.unwrap();
                    stores.edge(&team).await.unwrap();
                    stores.unlock_edge(held).await;
                })
            })
            .collect();
        // One thread: each of the ten has asked for its lock before this goes on.
        tokio::task::yield_now().await;

        let read = Limit::of(SOON).wait_for(stores.edge(&team)).await;
        assert!(
            read.is_ok_and(|read| read.unwrap().is_none()),
            "the holder reads what it holds the lock for"
        );
        let others = Limit::of(SOON).wait_for(stores.lock_edge(&other)).await;
        stores.unlock_edge(others.expect("another team's lock is not kept waiting").unwrap()).await;

        stores.unlock_edge(held).await;
        for one in waiting {
            Limit::of(SOON).wait_for(one).await.expect("each has its turn").unwrap();
        }
    });
}

/// A lock no request gives up waiting for keeps its connection until the last caller has gone.
#[test]
fn a_call_gives_up_on_a_lock_in_postgres_rather_than_wait_for_ever() {
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let limit: String = sqlx::query_scalar("SHOW lock_timeout").fetch_one(&stores.pool).await.unwrap();
        assert_eq!(limit, "10s");
        // Its caller waits longer, so that Postgres is the one to say so.
        assert!(stores.pool.silence() > Duration::from_secs(10), "{:?}", stores.pool.silence());
        assert_eq!(stores.pool.pool().options().get_acquire_timeout(), Duration::from_secs(10));
    });
}
