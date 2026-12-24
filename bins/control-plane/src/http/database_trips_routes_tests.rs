//! What saying where Weft's names are published costs a server's routing table (decision 0210): one trip more, for a
//! team of one project as for one of twenty.

use axum::http::{Method, StatusCode, header};
use weft_adapter_fakes::MemoryDns;
use weft_application::ServerKeys;
use weft_domain::{ServerId, TeamId};

use super::relay::{Relay, Trip, new_database};
use super::{MOST_CALLS, teams};
use crate::http::router;
use crate::http::session_tests::send;
use crate::names::publish_once;

/// The trips srv_octocat_0's table takes for a team of `size`, whose names are published: in all, and those that read
/// where.
async fn trips(size: usize) -> (usize, usize) {
    let database = new_database(&format!("routes_{size}")).await;
    teams::two_teams(&teams::plane(&database).await, size).await;
    let relay = Relay::to(&database).await;
    let state = teams::plane(&relay.url).await;
    publish_once(&state, &MemoryDns::default(), false).await.unwrap();
    let (team, server) = (TeamId::parse("team_octocat").unwrap(), ServerId::parse("srv_octocat_0").unwrap());
    let key = format!("Bearer {}", ServerKeys { auth: state.server_keys.as_ref() }.issue(&team, &server));
    let app = router(state);
    for _ in 0..MOST_CALLS {
        relay.take();
        let path = "/v1/agent/routes?server=srv_octocat_0";
        let sent = send(&app, Method::GET, path, &[(header::AUTHORIZATION, &key)], None).await;
        let table = String::from_utf8(sent.body).unwrap();
        assert_eq!(sent.status, StatusCode::OK, "{table}");
        assert!(table.contains(r#""published":["95.217.0.1"]"#), "{table}");
        let made = relay.take();
        if !made.prepares() {
            let reads = |trip: &&Trip| matches!(trip, Trip::Ran(words) if words.contains("published_names"));
            return (made.trips.len(), made.trips.iter().filter(reads).count());
        }
    }
    panic!("still prepares a statement after {MOST_CALLS} times");
}

#[tokio::test]
async fn a_routing_table_reads_where_names_are_published_once_however_many_projects_there_are() {
    let (one, many) = tokio::join!(trips(1), trips(20));
    assert_eq!(one.1, 1);
    assert_eq!(many, one);
}
