//! A request at the edge while its server's table changes between two of the router's looks at it, against a second
//! real router, the one that runs the app (`specs/tla/EdgeLooks.tla`).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::response::Response;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use weft_adapter_fakes::TestCa;
use weft_testkit::TempDir;

use super::tests::{HOST, app, passes_shop, server, shop, visit};
use crate::challenges::{First, first};
use crate::crossing::tests::{HERE, THERE, key as kept, router_at, serve_there};
use crate::{Certificates, Forwarder, RouterState, router, signed_pass};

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

/// This router, by a table that lists the key of the one that runs shop, at 127.0.0.2, and its data and that key.
async fn beside_srv_2(mut table: Value) -> (Arc<RouterState>, TempDir, String, [TempDir; 2]) {
    let keys = TempDir::new("router-edge-keys");
    let ((here, here_says), there_keys) = (kept(&keys), TempDir::new("router-edge-keys"));
    let (there, there_says) = kept(&there_keys);
    let forwards = [json!({"id": "srv_1", "address": HERE, "router_key": here_says})];
    let runs = json!({"routes": [shop()], "forwarders": [HERE], "routers": forwards});
    let there_dir = server(&runs, Some(&app("srv_2").await));
    let port = serve_there(&there_dir, router_at(&there_dir, 1, Some(&there))).await;
    table["routers"] = json!([{"id": "srv_2", "address": THERE, "router_key": there_says}]);
    let dir = server(&table, None);
    (router_at(&dir, port, Some(&here)), dir, there_says, [there_dir, keys])
}

/// The table after a change: nothing of shop, and no other server's key.
fn forgets(dir: &TempDir) {
    write(dir, &json!({"routes": []}));
}

/// A visitor's request for shop, as `serve::handle` hands it on.
fn asked() -> Request {
    let mut request = Request::get("/cart").header("host", HOST).body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from((VISITOR, 50_000))));
    crate::firewall::note_visitor(&mut request, &[]);
    request
}

/// shop's own answer, from srv_2, to the visitor it was told of over the channel.
async fn answered(response: Response) {
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    let body = String::from_utf8_lossy(&body);
    assert_eq!((status, &*body), (StatusCode::OK, "srv_2 | /cart | 198.51.100.7"));
}

fn passes_shop_there() -> Value {
    json!({"routes": [], "edge": {"address": "203.0.113.10", "passes": [{"host": HOST, "to": THERE}]}})
}

/// As visitors of an app that moved are led to its new server, the table changes between the look that chose the old one
/// and the word said to it: unsigned, that server closed the visitor's connection (CI run 51787918895).
#[tokio::test]
async fn signs_a_connection_for_the_server_it_chose_whatever_the_table_says_by_then() {
    let (here, dir, there_says, _kept) = beside_srv_2(passes_shop_there()).await;
    let to = super::passed_to(&here, HOST).unwrap();
    forgets(&dir);
    let (visitor, reached) = ("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let header = super::said(&here, (visitor, reached), &to);
    let own = here.forwarder.hop().unwrap().public_key();
    assert_eq!(signed_pass::check(&header, &own, &there_says, super::second(&here)), Ok(()));
}

#[tokio::test]
async fn sends_a_plain_request_over_the_channel_to_the_server_it_chose_whatever_the_table_says_by_then() {
    let (here, dir, _, _kept) = beside_srv_2(passes_shop_there()).await;
    let to = super::to_pass(&here, HOST, &asked()).unwrap();
    forgets(&dir);
    answered(super::send_on(&here, &to, HOST, asked()).await).await;
}

#[tokio::test]
async fn sends_a_request_over_the_channel_to_where_its_app_moved_whatever_the_table_says_by_then() {
    let mut left = shop();
    left["moving"] = json!({"part": "forwarding", "id": "mov_1", "to": THERE});
    let (here, dir, _, _kept) = beside_srv_2(json!({"routes": [left]})).await;
    let (route, _, _, to) = here.match_route(HOST, false).unwrap();
    forgets(&dir);
    answered(crate::moving::answer(&here, HOST, (route, to), asked()).await.0).await;
}

#[tokio::test]
async fn sends_a_request_over_the_channel_to_where_its_app_is_spread_whatever_the_table_says_by_then() {
    let mut spread = shop();
    spread["servers"] = json!([{"id": "srv_2", "address": THERE, "runs": ["rev_1"]}]);
    let (here, dir, _, _kept) = beside_srv_2(json!({"routes": [spread]})).await;
    let (route, matched, _, to) = here.match_route(HOST, false).unwrap();
    forgets(&dir);
    answered(crate::spread_on::answer(&here, HOST, (route, to), matched.unwrap(), asked()).await.0).await;
}
