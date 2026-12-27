//! A team's edge lock on Postgres: held by one holder at a time, asked about from a connection of its own. And an edge
//! that does not read back.

use weft_domain::{CloudKind, EdgeRecord, TeamId, Timestamp};
use weft_ports::{EdgeStore, EdgeWritten};

use super::{database_url, fresh, on_one_thread, run};

/// Whether the edge lock of the team `team` is free, asked from another thread on a connection of its own while the
/// caller's thread waits (it takes the lock and lets it go at once if so).
fn free(url: &str, team: &str) -> bool {
    use sqlx::Connection;
    let (url, team) = (url.to_owned(), team.to_owned());
    let ask = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let mut connection = sqlx::PgConnection::connect(&url).await.unwrap();
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('edge:' || $1, 0))")
                .bind(team)
                .fetch_one(&mut connection)
                .await
                .unwrap()
        })
    });
    ask.join().unwrap()
}

#[test]
fn holds_a_teams_edge_lock_until_it_is_given_back_and_no_other_teams() {
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let url = database_url(&stores);
        let team = TeamId::parse("team_a").unwrap();
        let held = stores.lock_edge(&team).await.unwrap();
        assert!(!free(&url, "team_a"), "another holder waits while it is held");
        assert!(free(&url, "team_b"), "each team's lock is its own");
        stores.unlock_edge(held).await;
        assert!(free(&url, "team_a"), "given back");
    });
}

/// Left out, as `edges` leaves it, the team would seem to have none, and its server free to remove.
#[test]
fn an_edge_that_does_not_read_back_is_neither_an_edge_nor_none_and_costs_no_other_team() {
    run(async {
        let (stores, ()) = fresh().await;
        let teams = ["team_a", "team_b", "team_c"].map(|team| TeamId::parse(team).unwrap());
        let mut kept = Vec::new();
        for team in &teams[..2] {
            let edge = EdgeRecord {
                team: team.clone(),
                cloud: CloudKind::Hetzner,
                address_id: "4711".to_owned(),
                address: "203.0.113.50".parse().unwrap(),
                region: None,
                holder: None,
                standby: None,
                routes: Default::default(),
                revision: 1,
                since: Timestamp::from_millis(1),
                ending: None,
                names_left: None,
                read_at: None,
            };
            assert_eq!(stores.start_edge(&edge).await.unwrap(), EdgeWritten::Done(edge.clone().into()));
            kept.push(edge);
        }
        let moon = "UPDATE edges SET cloud = 'the-moon' WHERE team = 'team_a'";
        assert_eq!(sqlx::query(moon).execute(&stores.pool).await.unwrap().rows_affected(), 1);
        assert_eq!(stores.edges().await.unwrap(), kept[1..], "a list leaves it out");
        let each = stores.edges_of(&teams).await.unwrap();
        assert_eq!((&each[&teams[1]], &each[&teams[2]]), (&Ok(Some(kept[1].clone())), &Ok(None)));
        let unread = stores.edge(&teams[0]).await.unwrap_err();
        assert_eq!(each[&teams[0]], Err(unread.clone()), "as its own read says");
        assert!(unread.to_string().contains("a row in `edges` does not read back"), "{unread}");
    });
}
