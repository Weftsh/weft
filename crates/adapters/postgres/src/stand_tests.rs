//! What an older control plane leaves of who drains a server (decision 1459): it changes how the server stands and says
//! nothing of who, as the release before 1459 does.

use weft_domain::{AgentReport, MoveCause, ServerId, Standing, TeamId, Timestamp};
use weft_ports::{MoveStore, ServerStore};

use crate::PgStores;
use crate::tests::{fresh, run};

const AT: Timestamp = Timestamp::from_millis(1_797_811_200_000);

/// `UPDATE` as the release before 1459 writes it.
async fn older_stands(stores: &PgStores, server: &ServerId, standing: Standing) {
    sqlx::query("UPDATE servers SET standing = $2 WHERE id = $1")
        .bind(server.as_str())
        .bind(standing.as_str())
        .execute(&stores.pool)
        .await
        .unwrap();
}

#[test]
fn a_drain_an_older_control_plane_ended_says_nothing_of_the_next() {
    run(async {
        let (stores, ()) = fresh().await;
        let (srv_1, srv_2) = (ServerId::parse("srv_1").unwrap(), ServerId::parse("srv_2").unwrap());
        for id in [&srv_1, &srv_2] {
            stores.seen(id, &TeamId::first(), &AgentReport::new("0.1.0", Some(4096)), AT).await.unwrap();
        }
        for (autoscaler, cause) in [(true, MoveCause::Autoscaler), (false, MoveCause::Drain)] {
            assert!(stores.stand(&srv_1, Standing::Active, Standing::Draining, autoscaler).await.unwrap());
            older_stands(&stores, &srv_1, Standing::Draining).await;
            assert_eq!(stores.drained_by(&srv_1).await.unwrap(), Some(cause), "it drains on");
            older_stands(&stores, &srv_1, Standing::Active).await;
            older_stands(&stores, &srv_1, Standing::Draining).await;
            assert_eq!(stores.drained_by(&srv_1).await.unwrap(), None, "not {cause:?}: nobody said");
            older_stands(&stores, &srv_1, Standing::Active).await;
        }
    });
}
