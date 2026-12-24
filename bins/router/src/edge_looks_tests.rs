//! A request at the edge while its server's table changes between two of the router's looks at it, against a second
//! real router, the one that runs the app (`specs/tla/EdgeLooks.tla`).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use serde_json::{Value, json};
use weft_adapter_fakes::TestCa;
use weft_testkit::TempDir;

use super::tests::{HOST, app, passes_shop, server, shop, visit};
use crate::challenges::{First, first};
use crate::{Certificates, Forwarder, RouterState, router};

const VISITOR: [u8; 4] = [198, 51, 100, 7];

fn write(dir: &TempDir, table: &Value) {
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
}

/// The router at the edge address, by `table`, which reaches the one that runs shop on `port`.
fn edge(table: &Value, port: u16) -> (Arc<RouterState>, TempDir) {
    let dir = server(table, None);
    let certificates = Certificates::load(dir.path().join("certs"), TestCa::new().unwrap());
    let wait = Duration::from_secs(10);
    let state = RouterState::new(dir.path()).with_wake_waits(wait, wait);
    (Arc::new(state.with_tls(Arc::new(certificates)).with_forwarder(Forwarder::plain(port))), dir)
}

/// The router of the server that runs shop: its port.
async fn runs_shop() -> (u16, TempDir) {
    let upstream = app("srv_2").await;
    let dir = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), Some(&upstream));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let service =
        router(Arc::new(RouterState::new(dir.path()))).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    (port, dir)
}

/// The first look, for a pass, is at the table before a change; the second, for the route, at the one after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passes_a_request_on_by_the_table_that_no_longer_has_its_route() {
    let (port, _runs) = runs_shop().await;
    let (edge, dir) = edge(&json!({"routes": []}), port);
    assert_eq!(visit(&edge, "/", VISITOR).await.0, StatusCode::NOT_FOUND, "nothing is deployed yet");

    write(&dir, &json!({"routes": [], "edge": passes_shop()}));
    let reading = edge.routes.hold_reading();
    let visited = tokio::spawn({
        let edge = Arc::clone(&edge);
        async move { visit(&edge, "/cart", VISITOR).await }
    });
    // Long enough for the request to look for a pass, and to wait for the change with its look for the route.
    std::thread::sleep(Duration::from_millis(300));
    drop(reading);
    let (status, body) = visited.await.unwrap();
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_2 | /cart | 198.51.100.7"));
}

/// The move is over while the server the app left still tries to reach the one it moved to.
#[tokio::test]
async fn passes_on_a_request_it_holds_as_the_move_of_its_app_ends() {
    let (port, _runs) = runs_shop().await;
    let mut leaves = shop();
    leaves["moving"] = json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.9"});
    let (edge, dir) = edge(&json!({"routes": [leaves], "edge": passes_shop_nowhere()}), port);
    let held = tokio::spawn({
        let edge = Arc::clone(&edge);
        async move { visit(&edge, "/cart", VISITOR).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held.is_finished());
    write(&dir, &json!({"routes": [], "edge": passes_shop()}));
    let (status, body) = held.await.unwrap();
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_2 | /cart | 198.51.100.7"));
}

/// The edge role of a server that passes nothing on.
fn passes_shop_nowhere() -> Value {
    json!({"address": "203.0.113.10", "passes": []})
}

/// A challenge the first look did not pass on, whose host the table passes on by now.
#[tokio::test]
async fn asks_the_server_an_app_runs_on_for_a_challenge_by_the_table_that_no_longer_has_its_route() {
    let (port, _runs) = runs_shop().await;
    let (edge, _dir) = edge(&json!({"routes": [], "edge": passes_shop()}), port);
    let challenge = Request::get("/.well-known/acme-challenge/theirs").header("host", HOST);
    let answered = first(&edge, challenge.body(Body::empty()).unwrap(), HOST).await;
    let First::Answered(answer) = answered else { panic!("a challenge is answered before anything else") };
    assert_eq!(answer.status(), StatusCode::OK);
}
