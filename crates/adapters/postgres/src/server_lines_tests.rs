//! The migration that adds the switch, on a database with servers in it, and what a retired server's row keeps.

use weft_domain::{ServerId, TeamId, Timestamp};
use weft_ports::ServerStore;

use crate::tests::{empty, fresh, run};
use crate::{Connections, PgStores, migrate};

/// As the release before writes a server: it names no switch.
async fn called_in(pool: &Connections, id: &str) {
    sqlx::query(
        "INSERT INTO servers (id, team, agent_version, first_seen, last_seen) VALUES ($1, 'team_a', '0.1.0', 5, 90) \
         ON CONFLICT (id) DO UPDATE SET last_seen = 100",
    )
    .bind(id)
    .execute(pool)
    .await
    .unwrap();
}

async fn rows(pool: &Connections) -> Vec<(String, bool)> {
    sqlx::query_as("SELECT id, sends_lines FROM servers ORDER BY id").fetch_all(pool).await.unwrap()
}

#[test]
fn the_migration_leaves_every_server_off_and_the_release_before_goes_on_writing_them() {
    run(async {
        let url = empty().await;
        let pool = Connections::to(&url).await;
        migrate::migrate_before(&pool, "server_lines").await;
        called_in(&pool, "srv_1").await;
        called_in(&pool, "srv_2").await;
        let stores = PgStores::connect(&url).await.unwrap();
        let team = TeamId::parse("team_a").unwrap();
        assert!(stores.sending_lines(&team).await.unwrap().is_empty(), "those there were");
        let first = ServerId::parse("srv_1").unwrap();
        assert!(stores.send_lines(&team, &first, true).await.unwrap());
        for id in ["srv_1", "srv_2", "srv_3"] {
            called_in(&pool, id).await;
        }
        let kept = [("srv_1", true), ("srv_2", false), ("srv_3", false)].map(|(id, on)| (id.to_owned(), on));
        assert_eq!(
            rows(&pool).await,
            kept,
            "a call to the release before changes none, and a new one is off"
        );
    });
}

#[test]
fn switching_on_a_retired_server_writes_nothing() {
    run(async {
        let (stores, ()) = fresh().await;
        let (team, server) = (TeamId::parse("team_a").unwrap(), ServerId::parse("srv_1").unwrap());
        assert!(stores.bury(&server, &team, Timestamp::from_millis(5)).await.unwrap());
        assert!(!stores.send_lines(&team, &server, true).await.unwrap());
        assert_eq!(rows(&stores.pool).await, [("srv_1".to_owned(), false)]);
    });
}
