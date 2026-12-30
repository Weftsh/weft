//! A plain request from the address of one of the team's edge servers: from an app there, which shares it, or passed on
//! by its router (decision 0167). An app's is passed on like any other's; one a router passed on never is, so two
//! servers whose tables each say the app runs on the other do not send it round (`specs/tla/EdgePasses.tla`). And an
//! authority's question that another router marked as sent on, which is answered where it lands, whoever sent it.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt;
use weft_adapter_crypto::RouterKey;
use weft_adapter_fakes::TestCa;
use weft_ports::Http01;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::tests::{HOST, app, server, shop, visit};
use crate::crossing::tests::{HERE, THERE, key as kept, router_at, serve_there};
use crate::hop::HopKey;
use crate::names::{CHALLENGE_SENT_ON, HOP_VISITOR};
use crate::{Certificates, Forwarder, RouterState, router};

const VISITOR: [u8; 4] = [198, 51, 100, 7];
/// One of the team's edge servers, whose apps call from its address.
const EDGE: [u8; 4] = [203, 0, 113, 20];
/// Who an app there says asked.
const NAMED: &str = "203.0.113.66";

fn key() -> RouterKey {
    kept(&TempDir::new("router-edge-apps-keys")).0
}

fn listed(id: &str, address: IpAddr, key: &RouterKey) -> Value {
    json!({"id": id, "address": address, "router_key": key.public_key()})
}

/// The edge role of a server that passes shop on to `to`.
fn passes_shop_to(to: IpAddr) -> Value {
    json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": to}]})
}

#[tokio::test]
async fn passes_on_a_plain_request_from_an_app_on_an_edge_server_as_that_servers() {
    let (holder_key, edge_key, third_key) = (key(), key(), key());
    let table =
        json!({"routes": [shop()], "forwarders": [HERE], "routers": [listed("srv_1", HERE, &holder_key)]});
    let third = server(&table, Some(&app("srv_3").await));
    let port = serve_there(&third, router_at(&third, 1, Some(&third_key))).await;
    let routers = [listed("srv_2", IpAddr::from(EDGE), &edge_key), listed("srv_3", THERE, &third_key)];
    let table = json!({
        "routes": [], "forwarders": [IpAddr::from(EDGE)], "routers": routers, "edge": passes_shop_to(THERE)
    });
    let holder_dir = server(&table, None);
    let holder = router_at(&holder_dir, port, Some(&holder_key));
    let mut request = Request::builder()
        .uri("/cart")
        .header("host", HOST)
        .header("x-forwarded-for", NAMED)
        .header(HOP_VISITOR, NAMED)
        .body(Body::empty())
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from((EDGE, 50_000))));
    let response = router(holder).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        (status, String::from_utf8_lossy(&body).as_ref()),
        (StatusCode::OK, "srv_3 | /cart | 203.0.113.20"),
        "answered where shop runs, as from the server the app is on, never from who it names"
    );
}

/// A router of an edge server that serves shop too, taking turns at it with the one at `other`, which it has the channel
/// to: reaching the team's routers on `port`, and holding `token`'s answer when it ordered the certificate.
fn taking_turns(
    other: (&str, IpAddr, &RouterKey),
    own: &RouterKey,
    port: u16,
    token: Option<&str>,
) -> (Arc<RouterState>, TempDir) {
    let (id, address, key) = other;
    let dir = server(
        &json!({
            "routes": [shop()], "forwarders": [address], "routers": [listed(id, address, key)],
            "edge": {"address": "203.0.113.10", "passes": [{"host": HOST, "to": address, "here": true}]}
        }),
        None,
    );
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    if let Some(token) = token {
        certificates.put(token, "held.thumbprint");
    }
    let state = Arc::into_inner(router_at(&dir, port, Some(own))).unwrap().with_tls(certificates);
    (Arc::new(state), dir)
}

#[tokio::test]
async fn answers_a_challenge_another_edge_servers_router_asks_for_whosever_turn_it_is() {
    let (holder_key, standby_key) = (key(), key());
    let (standby, standby_dir) = taking_turns(("srv_1", HERE, &holder_key), &standby_key, 1, None);
    let port = serve_there(&standby_dir, standby).await;
    let (holder, _dir) = taking_turns(("srv_2", THERE, &standby_key), &holder_key, port, Some("held"));
    // Marked by a server of the same spread production, unmarked by one an app moved from: both over plain HTTP, though
    // the two have the channel.
    for marked in [true, false] {
        for turn in 1..=4 {
            let mut request = Request::builder().uri("/.well-known/acme-challenge/held").header("host", HOST);
            if marked {
                request = request.header(CHALLENGE_SENT_ON, "1");
            }
            let mut request = request.body(Body::empty()).unwrap();
            request.extensions_mut().insert(ConnectInfo(SocketAddr::new(THERE, 50_000)));
            let response = router(Arc::clone(&holder)).oneshot(request).await.unwrap();
            let status = response.status();
            let body = response.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(
                (status, String::from_utf8_lossy(&body).as_ref()),
                (StatusCode::OK, "held.thumbprint"),
                "marked: {marked}, asked {turn} times: the router that holds the answer gives it"
            );
        }
    }
}

/// The routing table of a server shop is spread on, whose home at THERE has no part in the edge, so that the table names
/// it among no forwarders: it passes shop on to the home, and takes turns with it once it serves shop too (`here`).
fn spread_of(here: bool) -> Value {
    let mut route = shop();
    route["spread_from"] = json!("srv_1");
    route["servers"] = json!([{"id": "srv_1", "address": THERE, "runs": ["rev_1"]}]);
    let passes = json!([{"host": HOST, "to": THERE, "here": here}]);
    json!({"routes": [route], "edge": {"address": "203.0.113.10", "passes": passes}})
}

/// A router with TLS on for `table`, reaching the team's routers over plain HTTP on `port`, and holding the answer to
/// `held`.
fn holding(table: &Value, port: u16) -> (Arc<RouterState>, TempDir) {
    let dir = server(table, None);
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    certificates.put("held", "held.thumbprint");
    let state = RouterState::new(dir.path()).with_tls(certificates).with_forwarder(Forwarder::plain(port));
    (Arc::new(state), dir)
}

/// Serves `answers` on `listener`, each request taken as from `from`: how many it was asked.
fn counting(listener: TcpListener, from: IpAddr, answers: axum::Router) -> Arc<AtomicUsize> {
    let asked = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&asked);
    let counted = axum::Router::new().fallback(any(move |mut request: Request| {
        seen.fetch_add(1, Ordering::SeqCst);
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(from, 50_000)));
        answers.clone().oneshot(request)
    }));
    tokio::spawn(async move { axum::serve(listener, counted).await.unwrap() });
    asked
}

/// What `state` answers to `path` for shop, asked from `from` and marked as a challenge sent on when `marked`.
async fn asked(state: &Arc<RouterState>, path: &str, from: IpAddr, marked: bool) -> (StatusCode, String) {
    let mut request = Request::builder().uri(path).header("host", HOST);
    if marked {
        request = request.header(CHALLENGE_SENT_ON, "1");
    }
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new(from, 50_000)));
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).trim_end().to_owned())
}

#[tokio::test]
async fn answers_a_challenge_marked_as_sent_on_where_it_lands_whoever_sent_it() {
    for here in [false, true] {
        let home = TcpListener::bind((THERE, 0)).await.unwrap();
        let port = home.local_addr().unwrap().port();
        let homes = axum::Router::new().fallback(any(|| async { "the home's" }));
        let home_asked = counting(home, HERE, homes);
        let (spread, _dir) = holding(&spread_of(here), port);
        for turn in 1..=4 {
            assert_eq!(
                asked(&spread, "/.well-known/acme-challenge/held", THERE, true).await,
                (StatusCode::OK, "held.thumbprint".to_owned()),
                "here: {here}, asked {turn} times: the router that holds the answer gives it"
            );
            assert_eq!(
                asked(&spread, "/.well-known/acme-challenge/other", THERE, true).await,
                (StatusCode::NOT_FOUND, "No such challenge.".to_owned()),
                "here: {here}, asked {turn} times: it has no such answer, and says so"
            );
        }
        assert_eq!(home_asked.load(Ordering::SeqCst), 0, "here: {here}: no other server is asked");
    }
}

/// Shop moved from here to THERE, and a name still points here: with a part in the edge, which passes shop on, or none.
#[tokio::test]
async fn a_router_an_app_moved_away_from_asks_the_new_server_only_a_challenge_nobody_sent_on() {
    for edge in [None, Some(passes_shop_to(THERE))] {
        let new = TcpListener::bind((THERE, 0)).await.unwrap();
        let port = new.local_addr().unwrap().port();
        let new_asked =
            counting(new, HERE, axum::Router::new().fallback(any(|| async { "the new server's" })));
        let mut route = shop();
        route["moving"] = json!({"part": "forwarding", "id": "mov_1", "to": THERE});
        let (left, _dir) = holding(&json!({"routes": [route], "edge": edge}), port);
        let unknown = "/.well-known/acme-challenge/other";
        assert_eq!(
            asked(&left, unknown, VISITOR.into(), true).await,
            (StatusCode::NOT_FOUND, "No such challenge.".to_owned()),
            "edge: {edge:?}: one sent on here goes no further"
        );
        assert_eq!(new_asked.load(Ordering::SeqCst), 0, "edge: {edge:?}: the new server is asked nothing");
        assert_eq!(
            asked(&left, unknown, VISITOR.into(), false).await,
            (StatusCode::OK, "the new server's".to_owned()),
            "edge: {edge:?}: the authority's own is asked there"
        );
        assert_eq!(new_asked.load(Ordering::SeqCst), 1, "edge: {edge:?}");
        assert_eq!(
            asked(&left, "/.well-known/acme-challenge/held", THERE, true).await,
            (StatusCode::OK, "held.thumbprint".to_owned()),
            "edge: {edge:?}: what it holds, it answers"
        );
    }
}

#[tokio::test]
async fn a_spreads_answer_reaches_the_authority_through_a_home_that_has_no_part_in_the_edge() {
    let (here, there) = (listening(HERE).await, listening(THERE).await);
    let (spread_port, home_port) = (ports(&here).0, ports(&there).0);
    let (spread, _spread_dir) = holding(&spread_of(false), home_port);
    let mut route = shop();
    route["servers"] = json!([{"id": "srv_2", "address": HERE, "runs": []}]);
    let home_dir = server(&json!({"routes": [route]}), None);
    let certificates = Arc::new(Certificates::load(home_dir.path().join("certs"), TestCa::new().unwrap()));
    let home = RouterState::new(home_dir.path()).with_tls(certificates);
    let home = Arc::new(home.with_forwarder(Forwarder::plain(spread_port)));
    let spread_asked = counting(here.0, THERE, router(Arc::clone(&spread)));
    let home_asked = counting(there.0, HERE, router(home));
    // The authority asks at the edge address, which the spread's server holds.
    let answer = asked(&spread, "/.well-known/acme-challenge/held", VISITOR.into(), false).await;
    assert_eq!(answer, (StatusCode::OK, "held.thumbprint".to_owned()));
    let counts = (home_asked.load(Ordering::SeqCst), spread_asked.load(Ordering::SeqCst));
    assert_eq!(counts, (1, 1), "the home is asked once, and asks the spread's server once");
}

#[tokio::test]
async fn passes_on_any_other_request_that_carries_a_challenges_mark_as_if_it_had_none() {
    let home = TcpListener::bind((THERE, 0)).await.unwrap();
    let port = home.local_addr().unwrap().port();
    let home_dir = server(&json!({"routes": [shop()]}), Some(&app("srv_1").await));
    let homes = router(Arc::new(RouterState::new(home_dir.path())));
    let home_asked = counting(home, HERE, homes);
    let (spread, _dir) = holding(&spread_of(false), port);
    for (n, (from, marked)) in
        [(VISITOR.into(), false), (VISITOR.into(), true), (THERE, true)].into_iter().enumerate()
    {
        let (status, body) = asked(&spread, "/cart", from, marked).await;
        assert_eq!(status, StatusCode::OK, "from {from}, marked: {marked}: {body}");
        assert!(body.starts_with("srv_1 | /cart | "), "from {from}, marked: {marked}: {body}");
        assert_eq!(home_asked.load(Ordering::SeqCst), n + 1, "from {from}, marked: {marked}");
    }
}

/// One of two servers whose tables each say shop runs on the other: its address, its router's key, and whether its
/// table lists the other's.
struct Side {
    address: IpAddr,
    key: Option<RouterKey>,
    lists: bool,
}

/// Serves both `sides`, each passing shop on to the other, over plain HTTP and HTTPS: their routers, how many plain
/// requests either took from the other, and their data. A plain request is taken as from the other's address, which
/// loopback would not say.
async fn passing_to_each_other(sides: [Side; 2]) -> ([Arc<RouterState>; 2], Arc<AtomicUsize>, [TempDir; 2]) {
    let taken = Arc::new(AtomicUsize::new(0));
    let [a, b] = sides;
    let (a_ports, b_ports) = (listening(a.address).await, listening(b.address).await);
    let (a_at, b_at) = (ports(&a_ports), ports(&b_ports));
    let (a_state, a_dir) = side(&a, &b, a_ports, b_at, &taken);
    let (b_state, b_dir) = side(&b, &a, b_ports, a_at, &taken);
    ([a_state, b_state], taken, [a_dir, b_dir])
}

/// The plain listener and the HTTPS one of a server at `address`.
async fn listening(address: IpAddr) -> (TcpListener, TcpListener) {
    (TcpListener::bind((address, 0)).await.unwrap(), TcpListener::bind((address, 0)).await.unwrap())
}

fn ports((plain, tls): &(TcpListener, TcpListener)) -> (u16, u16) {
    (plain.local_addr().unwrap().port(), tls.local_addr().unwrap().port())
}

/// `own` served on its listeners, passing shop on to `other` at its ports.
fn side(
    own: &Side,
    other: &Side,
    (plain, tls): (TcpListener, TcpListener),
    (other_plain, other_tls): (u16, u16),
    taken: &Arc<AtomicUsize>,
) -> (Arc<RouterState>, TempDir) {
    let known = other.key.as_ref().filter(|_| own.lists);
    let routers: Vec<Value> = known.map(|key| listed("srv_other", other.address, key)).into_iter().collect();
    let table = json!({
        "routes": [], "forwarders": [other.address], "routers": routers, "edge": passes_shop_to(other.address)
    });
    let dir = server(&table, None);
    let mut forwarder = Forwarder::tls(other_plain, other_tls, rustls::RootCertStore::empty());
    if let Some(key) = &own.key {
        forwarder = forwarder.with_hop(HopKey::of(key).unwrap());
    }
    let state = Arc::new(RouterState::new(dir.path()).with_forwarder(forwarder));
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    tokio::spawn(crate::https::serve(tls, Arc::clone(&state), certificates));
    let (service, taken, from) = (router(Arc::clone(&state)), Arc::clone(taken), other.address);
    let counted = axum::Router::new().fallback(any(move |mut request: Request| {
        taken.fetch_add(1, Ordering::SeqCst);
        request.extensions_mut().insert(ConnectInfo(SocketAddr::new(from, 50_000)));
        service.clone().oneshot(request)
    }));
    tokio::spawn(async move { axum::serve(plain, counted).await.unwrap() });
    (state, dir)
}

#[tokio::test]
async fn two_routers_whose_tables_each_name_the_other_do_not_send_a_plain_request_round() {
    let (not_here, turned_away) = (StatusCode::NOT_FOUND, StatusCode::BAD_GATEWAY);
    // Which of the two has a key, whether the first's table lists the second's, and, asked at each of the two, the
    // answer and how many plain requests went between them.
    let cases = [
        ("keys on both", [true, true], true, [(not_here, 0), (not_here, 0)]),
        ("a key on the first", [true, false], true, [(not_here, 1), (not_here, 1)]),
        ("a key on neither", [false, false], true, [(not_here, 1), (not_here, 1)]),
        // The first's table is from before the second said its key: it passes the request on over plain HTTP, and lets
        // the second open no channel.
        ("a table that is behind", [true, true], false, [(turned_away, 1), (turned_away, 0)]),
    ];
    for (what, [first, second], lists, expected) in cases {
        let sides = [
            Side { address: HERE, key: first.then(key), lists },
            Side { address: THERE, key: second.then(key), lists: true },
        ];
        let (routers, taken, _data) = passing_to_each_other(sides).await;
        for (asked, (state, expected)) in routers.iter().zip(expected).enumerate() {
            taken.store(0, Ordering::SeqCst);
            let answer = Limit::of(Duration::from_secs(10)).wait_for(visit(state, "/", VISITOR)).await;
            let (status, body) = answer.unwrap_or_else(|_| panic!("{what}, asked {asked}: it went round"));
            assert_eq!((status, taken.load(Ordering::SeqCst)), expected, "{what}, asked {asked}: {body}");
        }
    }
}
