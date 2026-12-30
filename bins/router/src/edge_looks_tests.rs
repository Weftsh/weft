//! A request at the edge while its server's table changes between two of the router's looks at it, against a second
//! real router, the one that runs the app (`specs/tla/EdgeLooks.tla`), and what an edge server passes on while the
//! table that lists it is read (`specs/tla/TableLooks.tla`).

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
use weft_testkit::time_that_ran::Limit;

use super::tests::{HOST, app, from, get, passes_shop, server, shop, visit};
use crate::challenges::{First, first};
use crate::crossing::tests::{HERE, THERE, key as kept, router_at, serve_there};
use crate::state::tests::{once_another_has_read, waited_for, while_another_reads};
use crate::waits::OUTLASTS_A_HALT;
use crate::{Certificates, Forwarder, RouterState, proxy_v2, router, signed_pass};

const VISITOR: [u8; 4] = [198, 51, 100, 7];

fn write(dir: &TempDir, table: &Value) {
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
}

/// The router at the edge address, by `table`, which reaches the one that runs shop on `port`.
fn edge(table: &Value, port: u16) -> (Arc<RouterState>, TempDir) {
    let dir = server(table, None);
    let certificates = Certificates::load(dir.path().join("certs"), TestCa::new().unwrap());
    let state = RouterState::new(dir.path()).with_wake_waits(OUTLASTS_A_HALT, OUTLASTS_A_HALT);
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
    let (status, body) = Limit::of(Duration::from_secs(10)).wait_for(held).await.expect("held on").unwrap();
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
    assert_eq!(challenged(&edge, HOST).await, StatusCode::OK);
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

/// The router shop runs behind, over HTTPS, by a table that lists no edge server yet: what it knows, its port and data.
async fn lists_nobody(authority: &Arc<TestCa>) -> (Arc<RouterState>, u16, TempDir) {
    let dir = server(&json!({"routes": [shop()]}), Some(&app("srv_2").await));
    let (state, port) = over_https(&dir, authority, Forwarder::plain(80)).await;
    (state, port, dir)
}

/// A router over HTTPS at `dir`, which reaches the others with `forwarder`: what it knows, and its port.
async fn over_https(dir: &TempDir, authority: &Arc<TestCa>, forwarder: Forwarder) -> (Arc<RouterState>, u16) {
    let certificates = Certificates::load(dir.path().join("certs"), Arc::clone(authority));
    let certificates = Arc::new(certificates.with_dns(crate::tls::AlwaysResolves));
    let state = RouterState::new(dir.path()).with_tls(Arc::clone(&certificates)).with_forwarder(forwarder);
    let state = Arc::new(state);
    state.issue_certificates().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(crate::https::serve(listener, Arc::clone(&state), certificates));
    (state, port)
}

/// What an edge server says first of a visitor it passes on.
fn passed_on() -> Vec<u8> {
    proxy_v2::header(SocketAddr::from((VISITOR, 50_000)), "203.0.113.10:443".parse().unwrap())
}

/// The first visitors after edge mode is switched on: one was refused a secure connection (0.1.23, by hand).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_what_an_edge_server_passes_on_while_another_caller_reads_the_table_that_adds_it() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (state, port, dir) = lists_nobody(&authority).await;
    let early = get(from([127, 0, 0, 1], port).await, &authority, &passed_on()).await;
    assert!(early.is_err(), "no table lists it yet: {early:?}");

    write(&dir, &json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}));
    let reading = state.routes.hold_reading();
    let answer =
        tokio::spawn(async move { get(from([127, 0, 0, 1], port).await, &authority, &passed_on()).await });
    // Long enough for the router to read the header and look for who sent it.
    std::thread::sleep(Duration::from_millis(300));
    drop(reading);
    assert_eq!(answer.await.unwrap().as_deref(), Ok("srv_2 | / | 198.51.100.7"));
}

#[test]
fn turns_a_stranger_away_without_a_wait_where_the_table_has_not_changed() {
    let dir = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), None);
    let state = RouterState::new(dir.path());
    assert!(super::passes_here(&state, "127.0.0.1".parse().unwrap()));
    let stranger = while_another_reads(&state, || super::passes_here(&state, "127.0.0.9".parse().unwrap()));
    assert_eq!(stranger, Some(false));
}

#[test]
fn a_visitors_request_for_an_app_here_waits_for_no_change_being_read() {
    let dir = server(&json!({"routes": [shop()]}), None);
    let state = RouterState::new(dir.path());
    assert!(state.match_route(HOST, false).is_ok());
    write(&dir, &json!({"routes": [shop()], "forwarders": ["127.0.0.1"], "edge": passes_shop_nowhere()}));
    let found = while_another_reads(&state, || {
        let passed = (super::to_pass(&state, HOST, &asked()), super::passed_on(&state, HOST));
        (passed, state.match_route(HOST, false).is_ok())
    });
    assert_eq!(found, Some(((None, None), true)));
}

/// The first visitors after edge mode is switched on, at the server that is the edge from now on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn passes_on_a_connection_for_a_host_while_another_caller_reads_the_table_that_passes_it_on() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (runs, target, runs_dir) = lists_nobody(&authority).await;
    let dir = server(&json!({"routes": []}), None);
    let (state, port) = over_https(&dir, &Arc::new(TestCa::new().unwrap()), super::tests::on(target)).await;
    let early = get(from([127, 0, 0, 2], port).await, &authority, b"").await;
    assert!(early.is_err(), "no table passes it on yet: {early:?}");

    write(&runs_dir, &json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}));
    assert!(super::passes_here(&runs, "127.0.0.1".parse().unwrap()));
    write(&dir, &json!({"routes": [], "edge": passes_shop()}));
    let reading = state.routes.hold_reading();
    let answer = tokio::spawn(async move { get(from([127, 0, 0, 2], port).await, &authority, b"").await });
    // Long enough for the router to read the ClientHello and look for its host.
    std::thread::sleep(Duration::from_millis(300));
    drop(reading);
    assert_eq!(answer.await.unwrap().as_deref(), Ok("srv_2 | / | 127.0.0.1"));
    let unknown = while_another_reads(&state, || super::passed_on(&state, "nobody.example.com"));
    assert_eq!(unknown, Some(None), "a host no table passes on, with no wait once it is read");
}

/// What an authority's challenge for `host` gets at `state`.
async fn challenged(state: &RouterState, host: &str) -> StatusCode {
    let challenge = Request::get("/.well-known/acme-challenge/theirs").header("host", host);
    match first(state, challenge.body(Body::empty()).unwrap(), host).await {
        First::Answered(answer) => answer.status(),
        First::Carry(_) => panic!("a challenge is answered before anything else"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asks_the_server_a_change_another_caller_is_reading_passes_a_host_on_to_for_a_challenge() {
    let (port, _runs) = runs_shop().await;
    let (edge, dir) = edge(&json!({"routes": []}), port);
    assert_eq!(challenged(&edge, HOST).await, StatusCode::NOT_FOUND, "no table passes it on yet");
    write(&dir, &json!({"routes": [], "edge": passes_shop()}));
    let answer = once_another_has_read(&edge, || waited_for(challenged(&edge, HOST)));
    assert_eq!(answer, StatusCode::OK);
    let unknown = while_another_reads(&edge, || waited_for(challenged(&edge, "nobody.example.com")));
    assert_eq!(
        unknown,
        Some(StatusCode::NOT_FOUND),
        "a host no table passes on, with no wait once it is read"
    );
}

/// What the router writes to its log, kept.
#[derive(Clone, Default)]
struct Written(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Written {
    fn write(&mut self, said: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(said);
        Ok(said.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn says_which_stranger_it_closed_once_a_minute_however_many_come() {
    let dir = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), None);
    let clock = Arc::new(weft_adapter_fakes::ManualClock::at(0));
    let mut state = RouterState::new(dir.path());
    state.clock = Arc::<weft_adapter_fakes::ManualClock>::clone(&clock);
    let written = Written::default();
    let kept = written.clone();
    let log = tracing_subscriber::fmt().with_ansi(false).with_writer(move || kept.clone()).finish();
    weft_testkit::heard_by(log, || {
        assert!(super::passes_here(&state, "127.0.0.1".parse().unwrap()));
        for stranger in ["127.0.0.7", "127.0.0.8", "127.0.0.8"] {
            assert!(!super::passes_here(&state, stranger.parse().unwrap()));
        }
        clock.advance(Duration::from_secs(60));
        assert!(!super::passes_here(&state, "127.0.0.9".parse().unwrap()));
    });
    let written = String::from_utf8(written.0.lock().unwrap().clone()).unwrap();
    let lines: Vec<&str> = written.lines().collect();
    assert_eq!(lines.len(), 2, "{written}");
    assert!(lines[0].contains("WARN") && lines[0].contains("peer=127.0.0.7"), "{written}");
    assert!(lines[1].contains("peer=127.0.0.9"), "a minute later: {written}");
}
