//! What a server's routing table costs the database, for a team of one project as for one of twenty: where Weft's names
//! are published is read with what the team's apps serve (decision 0210), in no trip of its own.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::http::{Method, StatusCode, header};
use weft_adapter_fakes::MemoryDns;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};
use weft_ports::ProjectStore;

use super::super::routing_openers_teams_tests::{Opened, signing_in};
use super::super::routing_places_teams_tests::{Placed, plane};
use super::super::routing_serving_teams_tests::Served;
use super::super::tests;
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

/// What a server's table costs its team: the same with nothing out of the ordinary, once a domain pins a production, and
/// once a production spreads too and what the servers said of their apps is read.
const TABLES: [(&str, usize); 3] = [("plain", 2), ("pinned", 2), ("spread", 2)];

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

/// The code against `specs/tla/SpreadTable.tla`: with two reads, and a failover between them, a server's table could leave
/// out an app that the store has it run all along (`SpreadTableMC.must-fail-placements.cfg`), and its agent would stop it.
/// Where apps spread, are placed and move to is in the one statement a table is made of (its text is held to that in
/// `routing_look_tests.rs` of the adapter), which is asked once, and no other reads any of the three.
#[tokio::test]
async fn a_table_reads_spreads_placements_and_moves_at_one_moment() {
    let database = new_database("one_moment").await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, 1).await;
    teams::moved(&state, 1).await;
    teams::spread(&state, teams::PROJECT).await;
    let made = asked(&database, "srv_octocat_1").await;
    // A statement is told by its first words and the last table it reads.
    let reads = |of: &str| {
        let trips = made.trips.iter().enumerate();
        trips.filter(|(_, t)| matches!(t, Trip::Ran(sql) if sql.contains(of))).map(|(n, _)| n).collect()
    };
    let gathered: Vec<usize> = reads("SELECT (SELECT json_agg(");
    assert_eq!((gathered.len(), gathered), (1, reads(" FROM published_names ")), "{:?}", made.trips);
    for table in ["spreads", "placements", "moves"] {
        assert!(reads(&format!(" FROM {table} ")).is_empty(), "{table} by itself: {:?}", made.trips);
    }
}

#[tokio::test]
async fn postgres_makes_every_server_the_table_the_stores_in_memory_do_for_each_of_two_teams() {
    let alike = tests::state();
    let database = new_database("places_two").await;
    let mut state = teams::plane(&database).await;
    state.domains = alike.domains.clone();
    state.freeze_previews_after = alike.freeze_previews_after;
    state.signer = Arc::clone(&alike.signer);
    state.names_published.store(false, Ordering::Relaxed);
    let (kept, memory) = (plane(state), plane(alike));
    let (ours, expected) = (Placed::of(&kept, "octocat").await, Placed::of(&memory, "octocat").await);
    let alone = expected.tables().await;
    assert!(alone.len() > 3 && ["home", "more", "quiet"].iter().all(|server| alone.contains_key(*server)));
    assert_eq!(ours.tables().await, alone, "alone");
    let (theirs, others) = (Placed::of(&kept, "hubot").await, Placed::of(&memory, "hubot").await);
    assert_eq!(ours.tables().await, alone, "beside another team");
    assert_eq!(theirs.tables().await, others.tables().await);

    let shop = memory.0.projects.by_id(&expected.id("shop").await).await.unwrap().unwrap();
    crate::fixtures::stop(&memory.0, &shop).await;
    let stops =
        "UPDATE projects SET stops = 2, stopped_at = 5, stopped_by = 'octocat' WHERE name = 'octocat-shop'";
    run(&database, stops).await;
    let stopped = expected.tables().await;
    assert!(stopped.values().all(|table| table.contains(r#""stopped":[{"#)), "{stopped:?}");
    assert_eq!(ours.tables().await, stopped, "shop stopped");
}

/// The code against `specs/tla/ShareLinks.tla`: a table made on Postgres names a revoked link until a day after it runs
/// out, as one made in memory does (`each_of_two_teams_is_opened_by_its_own_alone`), and lets in nobody else.
#[tokio::test]
async fn postgres_tells_every_server_who_may_open_its_apps_as_the_stores_in_memory_do() {
    let alike = tests::state();
    let mut state = teams::plane(&new_database("openers_two").await).await;
    state.domains = alike.domains.clone();
    state.freeze_previews_after = alike.freeze_previews_after;
    state.public_url.clone_from(&alike.public_url);
    state.signer = Arc::clone(&alike.signer);
    state.names_published.store(false, Ordering::Relaxed);
    let (kept, memory) = (signing_in(state), signing_in(alike));
    let (ours, expected) = (Opened::of(&kept, "octocat").await, Opened::of(&memory, "octocat").await);
    let alone = expected.tables().await;
    let named = |link: &str| alone["home"].contains(&format!("\"shl_octocat_{link}\""));
    assert!(named("revoked") && named("out") && !named("forgotten") && !named("older") && !named("good"));
    assert_eq!(ours.tables().await, alone, "alone");
    let (theirs, others) = (Opened::of(&kept, "hubot").await, Opened::of(&memory, "hubot").await);
    assert_eq!(ours.tables().await, alone, "beside another team");
    assert_eq!(theirs.tables().await, others.tables().await);
    assert_eq!((ours.read().await, theirs.read().await), (expected.read().await, others.read().await));
}

#[tokio::test]
async fn postgres_tells_every_server_what_its_apps_serve_as_the_stores_in_memory_do() {
    let alike = tests::state();
    let mut state = teams::plane(&new_database("serving_two").await).await;
    state.domains = alike.domains.clone();
    state.freeze_previews_after = alike.freeze_previews_after;
    state.signer = Arc::clone(&alike.signer);
    alike.names_published.store(true, Ordering::Relaxed);
    let (kept, memory) = (plane(state), plane(alike));
    let (ours, expected) = (Served::of(&kept, "octocat").await, Served::of(&memory, "octocat").await);
    let alone = expected.tables().await;
    assert!(["home", "more"].iter().all(|server| alone[*server].contains(r#""runs":["rev_"#)), "{alone:?}");
    assert_eq!(ours.tables().await, alone, "alone");
    let (theirs, others) = (Served::of(&kept, "hubot").await, Served::of(&memory, "hubot").await);
    assert_eq!(ours.tables().await, alone, "beside another team");
    assert_eq!(theirs.tables().await, others.tables().await);
    assert_eq!((ours.read().await, theirs.read().await), (expected.read().await, others.read().await));
}

/// Told of no edge, a server drops its address: one that does not read back is no table.
#[tokio::test]
async fn no_table_is_sent_while_the_team_s_edge_does_not_read_back() {
    let database = new_database("bad_edge").await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, 1).await;
    let app = router(state.clone());
    let edge = "INSERT INTO edges (team, cloud, address_id, address, holder, revision, since) VALUES \
                ('team_octocat', 'hetzner', '1', 'nowhere', 'srv_octocat_0', 1, 1)";
    run(&database, edge).await;
    let (status, said) = table(&app, &state, "srv_octocat_0").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{said}");
    run(&database, "UPDATE edges SET address = '198.51.100.9'").await;
    let (status, said) = table(&app, &state, "srv_octocat_0").await;
    assert_eq!(status, StatusCode::OK, "{said}");
}

#[tokio::test]
async fn a_routing_table_reads_where_names_are_published_once_however_many_projects_there_are() {
    let (one, many) = tokio::join!(trips(1), trips(20));
    assert_eq!(one.1, 1);
    assert_eq!(many, one);
}

/// All that a team's tables are made of, in the tables of the database that hold it.
const READ: [&str; 24] = [
    "projects",
    "takedowns",
    "spreads",
    "placements",
    "domains",
    "moves",
    "servers",
    "edges",
    "cloud_servers",
    "app_state_words",
    "app_states",
    "share_links",
    "revisions",
    "aliases",
    "published_names",
    "networks",
    "network_projects",
    "bypass_tokens",
    "members",
    "marketplace_services",
    "marketplace_links",
    "marketplace_gone",
    "marketplace_backup_config",
    "storage_connections",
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
