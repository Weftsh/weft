//! What saying where Weft's names are published costs a server's routing table (decision 0210): one trip more, for a
//! team of one project as for one of twenty.

use axum::Router;
use axum::http::{Method, StatusCode, header};
use weft_adapter_fakes::MemoryDns;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::relay::{Counted, Relay, Trip, new_database, run};
use super::{MOST_CALLS, teams, verdict};
use crate::http::router;
use crate::http::session_tests::send;
use crate::names::publish_once;
use crate::state::{AppState, Postgres};

/// Asks the control plane of `state` for the table of `octocat`'s `server`, with the server's own key.
async fn table(app: &Router, state: &AppState<Postgres>, server: &str) -> (StatusCode, String) {
    let (team, id) = (TeamId::parse("team_octocat").unwrap(), ServerId::parse(server).unwrap());
    let key = format!("Bearer {}", ServerKeys { auth: state.server_keys.as_ref() }.issue(&team, &id));
    let path = format!("/v1/agent/routes?server={server}");
    let sent = send(app, Method::GET, &path, &[(header::AUTHORIZATION, &key)], None).await;
    (sent.status, String::from_utf8(sent.body).unwrap())
}

/// What the table of `octocat`'s `server` costs a control plane on `database` that publishes its names, once every
/// connection it gets has prepared its statements.
async fn asked(database: &str, server: &str) -> Counted {
    let relay = Relay::to(database).await;
    let state = teams::plane(&relay.url).await;
    publish_once(&state, &MemoryDns::default(), false).await.unwrap();
    let app = router(state.clone());
    for _ in 0..MOST_CALLS {
        relay.take();
        let (status, table) = table(&app, &state, server).await;
        assert_eq!(status, StatusCode::OK, "{table}");
        assert!(table.contains(r#""published":["95.217.0.1"]"#), "{table}");
        let made = relay.take();
        if !made.prepares() {
            return made;
        }
    }
    panic!("still prepares a statement after {MOST_CALLS} times");
}

/// The trips srv_octocat_0's table takes for a team of `size`, whose names are published: in all, and those that read
/// where.
async fn trips(size: usize) -> (usize, usize) {
    let database = new_database(&format!("routes_{size}")).await;
    teams::two_teams(&teams::plane(&database).await, size).await;
    let made = asked(&database, "srv_octocat_0").await;
    let reads = |trip: &&Trip| matches!(trip, Trip::Ran(words) if words.contains("published_names"));
    (made.trips.len(), made.trips.iter().filter(reads).count())
}

/// What a server's table costs its team: with nothing that needs a read of its own, once a domain pins a production
/// (the newest moves off its servers), and once a production spreads too (what the servers said of their apps).
const TABLES: [(&str, usize); 3] = [("plain", 17), ("pinned", 18), ("spread", 19)];

#[tokio::test]
async fn a_table_makes_its_number_of_trips_for_one_project_and_for_twenty() {
    let mut wrong = String::new();
    for size in [1, 20] {
        let database = new_database(&format!("tables_{size}")).await;
        let state = teams::plane(&database).await;
        teams::two_teams(&state, size).await;
        for (team, number) in TABLES {
            match team {
                "pinned" => teams::moved(&state, size).await,
                "spread" => teams::spread(&state, teams::PROJECT).await,
                _ => {}
            }
            // Where the first project runs now.
            let server =
                if team == "plain" { "srv_octocat_0".to_owned() } else { format!("srv_octocat_{size}") };
            let made = asked(&database, &server).await;
            wrong.extend(verdict(&format!("The table of a {team} team of {size}"), number, &made));
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

#[tokio::test]
async fn a_routing_table_reads_where_names_are_published_once_however_many_projects_there_are() {
    let (one, many) = tokio::join!(trips(1), trips(20));
    assert_eq!(one.1, 1);
    assert_eq!(many, one);
}

/// All that a team's tables are made of, in the tables of the database that hold it.
const READ: [&str; 16] = [
    "projects",
    "takedowns",
    "spreads",
    "placements",
    "domains",
    "moves",
    "servers",
    "edges",
    "app_state_words",
    "share_links",
    "revisions",
    "aliases",
    "published_names",
    "networks",
    "network_projects",
    "bypass_tokens",
];

#[tokio::test]
async fn no_table_is_sent_while_any_part_of_it_cannot_be_read() {
    let database = new_database("unread").await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, 1).await;
    teams::moved(&state, 1).await;
    teams::spread(&state, teams::PROJECT).await;
    let app = router(state.clone());
    for part in READ {
        run(&database, &format!("ALTER TABLE {part} RENAME TO away")).await;
        let (status, said) = table(&app, &state, "srv_octocat_1").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{part}: {said}");
        assert!(!said.contains("routes"), "{part}: {said}");
        run(&database, &format!("ALTER TABLE away RENAME TO {part}")).await;
        let (status, said) = table(&app, &state, "srv_octocat_1").await;
        assert_eq!(status, StatusCode::OK, "{part}: {said}");
    }
}
