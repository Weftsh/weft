//! An edge server's router passing on a production spread across its team's servers (decision 0178): each connection
//! goes to the next server serving it, this server's own turn answered here where it serves it too, and each plain
//! request likewise. shop's two other servers are routers of their own at 127.0.0.1 and 127.0.0.3 on one port, as a
//! team's routers all take HTTPS on one, each app saying which server it is.

use std::net::SocketAddr;
use std::sync::Arc;

use serde_json::{Value, json};
use weft_adapter_fakes::TestCa;
use weft_testkit::TempDir;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_contracts::{LOCAL_KEY_FILE, LOCAL_KEY_HEADER};

use super::tests::{HOST, app, from, get, https, https_at, on, server, shop, visit};
use crate::{Certificates, Forwarder, RouterState, router};

/// The edge role that passes shop on to the servers at `to` and `also` in turn, and answers a turn here when `here`.
fn in_turn(to: &str, also: &[&str], here: bool) -> Value {
    json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": to, "also": also, "here": here}]})
}

/// The data of a server serving shop, its app answering as `name`, believing the edge server at 127.0.0.1.
async fn serving(name: &'static str) -> TempDir {
    server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), Some(&app(name).await))
}

/// shop's routers on srv_2 at 127.0.0.1 and srv_3 at 127.0.0.3, taking HTTPS on one port: the port, and their data.
async fn two_servers(authority: &Arc<TestCa>) -> (u16, [TempDir; 2]) {
    let first = serving("srv_2").await;
    let port = https(&first, authority, |_| Forwarder::plain(1)).await;
    let second = serving("srv_3").await;
    https_at(&second, authority, |_| Forwarder::plain(1), SocketAddr::from(([127, 0, 0, 3], port))).await;
    (port, [first, second])
}

/// Which server's app answered.
fn who(answer: &str) -> &str {
    answer.split(" | ").next().unwrap_or_default()
}

/// What answers four visitors' connections to the edge router at `port`, each a connection of its own.
async fn four_visits(port: u16, authority: &TestCa) -> Vec<String> {
    let mut answered = Vec::new();
    for _ in 0..4 {
        let answer = get(from([127, 0, 0, 2], port).await, authority, b"").await.unwrap();
        answered.push(who(&answer).to_owned());
    }
    answered
}

#[tokio::test]
async fn passes_each_connection_for_a_spread_production_to_the_next_server_serving_it() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (port, _servers) = two_servers(&authority).await;
    let edge_dir = server(&json!({"routes": [], "edge": in_turn("127.0.0.1", &["127.0.0.3"], false)}), None);
    let edge = https(&edge_dir, &Arc::new(TestCa::new().unwrap()), |_| on(port)).await;
    assert_eq!(four_visits(edge, &authority).await, ["srv_2", "srv_3", "srv_2", "srv_3"]);
}

#[tokio::test]
async fn answers_its_own_turn_here_where_it_serves_the_spread_production_too() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (port, _servers) = two_servers(&authority).await;
    let table = json!({"routes": [shop()], "edge": in_turn("127.0.0.3", &[], true)});
    let edge_dir = server(&table, Some(&app("srv_1").await));
    let edge = https(&edge_dir, &authority, |_| on(port)).await;
    assert_eq!(
        four_visits(edge, &authority).await,
        ["srv_1", "srv_3", "srv_1", "srv_3"],
        "what a connection answered here asks is answered here, not passed on again"
    );
}

#[tokio::test]
async fn sends_each_plain_request_for_a_spread_production_to_the_next_server_serving_it() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let second = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 3], port))).await.unwrap();
    let dirs = [serving("srv_2").await, serving("srv_3").await];
    for (listener, dir) in [listener, second].into_iter().zip(&dirs) {
        let service = router(Arc::new(RouterState::new(dir.path())))
            .into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    }
    let edge_dir = server(&json!({"routes": [], "edge": in_turn("127.0.0.1", &["127.0.0.3"], false)}), None);
    let certificates = Arc::new(Certificates::load(edge_dir.path().join("certs"), TestCa::new().unwrap()));
    let edge = Arc::new(
        RouterState::new(edge_dir.path()).with_tls(certificates).with_forwarder(Forwarder::plain(port)),
    );
    let mut answered = Vec::new();
    for _ in 0..4 {
        let (_, body) = visit(&edge, "/cart", [198, 51, 100, 7]).await;
        answered.push(body);
    }
    let expected = ["srv_2", "srv_3", "srv_2", "srv_3"].map(|name| format!("{name} | /cart | 198.51.100.7"));
    assert_eq!(answered, expected, "each with who sent it");
}

/// The edge server's own crons and jobs for a production it serves too come to its own router with its own key: the
/// server whose turn it is would take them for a visitor's, refuse them at the firewall or sign-in, or run them on an
/// app this server never asked.
#[tokio::test]
async fn an_edge_servers_own_crons_never_leave_it_for_the_server_whose_turn_it_is() {
    let away = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = away.local_addr().unwrap().port();
    let there = serving("srv_2").await;
    let service =
        router(Arc::new(RouterState::new(there.path()))).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(away, service).await.unwrap() });
    let table = json!({"routes": [shop()], "edge": in_turn("127.0.0.1", &[], true)});
    let edge_dir = server(&table, Some(&app("srv_1").await));
    std::fs::write(edge_dir.path().join(LOCAL_KEY_FILE), "wlk_ours").unwrap();
    let edge = Arc::new(RouterState::new(edge_dir.path()).with_forwarder(Forwarder::plain(port)));
    let asked = async |from: [u8; 4], key: &str| {
        let mut request = Request::builder().uri("/api/cron").header("host", HOST);
        request = request.header(LOCAL_KEY_HEADER, key);
        let mut request = request.body(Body::empty()).unwrap();
        request.extensions_mut().insert(ConnectInfo(SocketAddr::from((from, 50_000))));
        let answer = router(Arc::clone(&edge)).oneshot(request).await.unwrap();
        let body = answer.into_body().collect().await.unwrap().to_bytes();
        who(&String::from_utf8_lossy(&body)).to_owned()
    };
    for _ in 0..4 {
        assert_eq!(asked([127, 0, 0, 1], "wlk_ours").await, "srv_1", "this server's own");
    }
    let mut visitors = Vec::new();
    for _ in 0..4 {
        visitors.push(asked([198, 51, 100, 7], "wlk_ours").await);
    }
    assert!(
        visitors.contains(&"srv_2".to_owned()),
        "a visitor's takes its turn, whatever it says: {visitors:?}"
    );
}
