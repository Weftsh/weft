//! What a server's claim costs, now that a build is handed out with what is set aside for its app (decision 0257):
//! three reads for a build handed out, and none for a claim with nothing to do, which comes every few seconds.

use axum::Router;
use axum::http::{Method, header};
use serde_json::{Value, json};

use super::super::session_tests::send;
use super::super::tests::{AGENT_TOKEN, TOKEN};
use super::MOST_CALLS;
use super::relay::{Counted, Relay, Trip, new_database};
use super::teams::plane;
use crate::http::router;

async fn ask(app: &Router, path: &str, body: Value) -> Value {
    let token = if path.starts_with("/v1/agent/") { AGENT_TOKEN } else { TOKEN };
    let bearer = format!("Bearer {token}");
    let sent = send(app, Method::POST, path, &[(header::AUTHORIZATION, bearer.as_str())], Some(body)).await;
    assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
    serde_json::from_slice(&sent.body).unwrap()
}

/// Which of the tables that say what is set aside `made` read, in turn, after its last read of `after`.
fn placing(made: &Counted, after: &str) -> Vec<&'static str> {
    let reads = |trip: &Trip, table: &str| matches!(trip, Trip::Ran(words) if words.contains(&format!(" FROM {table} ")));
    let from = made.trips.iter().rposition(|trip| reads(trip, after)).map_or(0, |at| at + 1);
    let of = |trip| ["spreads", "placements", "moves"].into_iter().find(|table| reads(trip, table));
    made.trips.iter().skip(from).filter_map(of).collect()
}

#[tokio::test]
async fn a_claim_reads_what_is_set_aside_only_as_it_hands_a_build_out() {
    let relay = Relay::to(&new_database("claims").await).await;
    let app = router(plane(&relay.url).await);
    let claim = async || {
        relay.take();
        let hello = json!({"server": "srv_1", "memory_mb": 65536});
        let answer = ask(&app, "/v1/agent/claim", hello).await;
        (answer, relay.take())
    };
    claim().await;
    ask(&app, "/v1/projects", json!({"name": "shop", "repo": "acme/shop"})).await;
    for _ in 0..MOST_CALLS {
        let (none, idle) = claim().await;
        assert_eq!(none, json!({}));
        ask(&app, "/v1/projects/shop/deployments", json!({})).await;
        let (given, giving) = claim().await;
        assert_eq!(given["job"]["work"]["memory_mb"], 512, "{given}");
        let report = format!("/v1/agent/jobs/{}/report", given["job"]["id"].as_str().unwrap());
        ask(&app, &report, json!({"server": "srv_1", "succeeded": true})).await;
        if idle.prepares() || giving.prepares() {
            continue;
        }
        assert_eq!(placing(&idle, ""), [""; 0], "{idle:?}");
        // Choosing the build reads the placements and the moves too, and comes before the job is put together, whose
        // last read was of what production serves.
        assert_eq!(placing(&giving, "aliases"), ["spreads", "placements", "moves"], "{giving:?}");
        return;
    }
    panic!("still prepares a statement after {MOST_CALLS} times");
}
