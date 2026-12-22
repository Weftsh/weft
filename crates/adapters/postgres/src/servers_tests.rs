//! A server's row as the release before this one wrote it, or writes it beside this one while the control plane itself is
//! updated: it knows nothing of since when a server has said where it is (decision 0167).

use weft_domain::{AgentReport, ServerId, TeamId, Timestamp};
use weft_ports::ServerStore;

use crate::tests::{fresh, run};

#[test]
fn takes_what_a_server_said_only_to_the_release_before_as_said_since_its_last_call_there() {
    run(async {
        let (stores, ()) = fresh().await;
        let (server, team) = (ServerId::parse("srv_1").unwrap(), TeamId::parse("team_a").unwrap());
        sqlx::query(
            "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, address, router_key) \
             VALUES ('srv_1', 'team_a', '0.1.0', 5, 90, '198.51.100.1', 'ed25519:aa')",
        )
        .execute(&stores.pool)
        .await
        .unwrap();
        let address = core::net::IpAddr::from([198, 51, 100, 1]);
        let report = AgentReport {
            address: Some(address),
            router_key: Some("ed25519:bb".to_owned()),
            ..AgentReport::new("0.2.0", None)
        };
        assert!(stores.seen(&server, &team, &report, Timestamp::from_millis(100)).await.unwrap());
        let held = stores.list(&team).await.unwrap().remove(0).held;
        assert_eq!(held.address, Some((address, Timestamp::from_millis(90))));
        assert_eq!(held.router_key, Some(("ed25519:bb".to_owned(), Timestamp::from_millis(100))));
    });
}

/// What the servers there had said when the migration ran counts from their first call: none of them loses its address to
/// one that says it after.
#[test]
fn the_migration_takes_what_servers_had_said_as_said_since_their_first_call() {
    run(async {
        let (stores, ()) = fresh().await;
        sqlx::query(
            "INSERT INTO servers (id, team, agent_version, first_seen, last_seen, address, router_key) \
             VALUES ('srv_1', 'team_a', '0.1.0', 5, 90, '198.51.100.1', 'ed25519:aa')",
        )
        .execute(&stores.pool)
        .await
        .unwrap();
        for update in include_str!("../migrations/0108_server_address_held.sql").lines() {
            if update.starts_with("UPDATE") {
                sqlx::query(update).execute(&stores.pool).await.unwrap();
            }
        }
        let held = stores.list(&TeamId::parse("team_a").unwrap()).await.unwrap().remove(0).held;
        let first = Timestamp::from_millis(5);
        assert_eq!(held.address, Some((core::net::IpAddr::from([198, 51, 100, 1]), first)));
        assert_eq!(held.router_key, Some(("ed25519:aa".to_owned(), first)));
    });
}
