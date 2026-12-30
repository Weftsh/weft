//! One address holding connections open: held to its part of the router's, and nobody else to anything.

use std::convert::Infallible;
use std::time::Duration;

use axum::body::Body;
use hyper::Request;
use hyper::body::Incoming;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use weft_testkit::TempDir;

use super::*;
use crate::state::tests::{once_another_has_read, while_another_reads};
use crate::stopping::Stop;
use crate::waits::Waits;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// A router one address may hold `most` connections to.
fn router(most: usize) -> (TempDir, RouterState) {
    let dir = TempDir::new("router-connections");
    let key = "02".repeat(32);
    let table = json!({
        "routes": [], "forwarders": ["203.0.113.20"],
        "routers": [{"id": "srv_2", "address": "203.0.113.21", "router_key": key}]
    });
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    let mut state = RouterState::new(dir.path())
        .with_trusted_proxies(vec![weft_domain::IpNet::parse("198.51.100.0/24").unwrap()]);
    state.connections = Connections::at_most(most);
    (dir, state)
}

fn open(state: &RouterState) -> usize {
    state.connections.open.lock().unwrap().values().sum()
}

/// A thousand people in one building, each with a page's six connections and one kept open, are one address here.
#[test]
fn an_office_behind_one_address_is_let_in_and_one_address_never_has_them_all() {
    let connections = Connections::within(65_536);
    let office: Vec<Place> = (0..7_000).map_while(|_| connections.one_more(ip("203.0.113.7"))).collect();
    assert_eq!(office.len(), 7_000);
    let rest: Vec<Place> = (0..65_536).map_while(|_| connections.one_more(ip("203.0.113.7"))).collect();
    assert!(office.len() + rest.len() <= 65_536 / 4, "each takes a file, and one more to the app");
}

#[test]
fn an_address_over_its_part_is_closed_and_every_other_is_let_in() {
    let (_dir, state) = router(2);
    let first = let_in(&state, ip("203.0.113.7")).unwrap();
    let second = let_in(&state, ip("203.0.113.7")).unwrap();
    assert!(let_in(&state, ip("203.0.113.7")).is_none());
    assert!(
        let_in(&state, ip("::ffff:203.0.113.7")).is_none(),
        "the same address, as a dual-stack socket has it"
    );
    assert!(let_in(&state, ip("203.0.113.8")).is_some());
    drop(first);
    let back = let_in(&state, ip("203.0.113.7"));
    assert!(back.is_some(), "one that ends makes room for one");
    let here: Vec<_> = (1..=3).filter_map(|n| let_in(&state, ip(&format!("2001:db8:0:1::{n}")))).collect();
    assert_eq!(here.len(), 2, "an IPv6 host is given a whole /64");
    assert!(let_in(&state, ip("2001:db8:0:2::1")).is_some());
    drop((here, back, second));
    assert_eq!(open(&state), 0, "and nothing is left counted");
}

#[test]
fn whoever_carries_other_peoples_visitors_is_never_closed() {
    let (_dir, state) = router(1);
    let carriers = [
        ("127.0.0.1", "this server's own crons and jobs"),
        ("::1", "the same"),
        ("198.51.100.9", "a trusted proxy"),
        ("162.158.10.1", "Cloudflare"),
        ("203.0.113.20", "an edge server from before keys"),
        ("::ffff:203.0.113.21", "one of the team's servers"),
    ];
    for (address, who) in carriers {
        let held: Vec<_> = (0..5).filter_map(|_| let_in(&state, ip(address))).collect();
        assert_eq!(held.len(), 5, "{who}");
    }
}

/// An edge server just added brings every visitor's connection from its one address.
#[test]
fn a_server_a_change_another_caller_is_reading_adds_is_never_closed() {
    let (dir, state) = router(1);
    let (added, stranger) = ("203.0.113.30", "203.0.113.31");
    let _held = [added, stranger].map(|address| let_in(&state, ip(address)).unwrap());
    let write = |table: Value| std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    let key = "03".repeat(32);
    for table in [
        json!({"routes": [], "forwarders": [added]}),
        json!({"routes": [], "routers": [{"id": "srv_3", "address": added, "router_key": key}]}),
    ] {
        write(json!({"routes": []}));
        assert!(let_in(&state, ip(added)).is_none(), "not listed yet");
        write(table);
        assert!(once_another_has_read(&state, || let_in(&state, ip(added)).is_some()));
    }
    let unlisted = while_another_reads(&state, || let_in(&state, ip(stranger)).is_some());
    assert_eq!(unlisted, Some(false), "whom no table lists, with no wait once it is read");
}

/// Asks the router at `address` for a page: the first line of its answer, or none when it closed the connection.
async fn ask(stream: &mut TcpStream) -> Option<String> {
    let _written = stream.write_all(b"GET / HTTP/1.1\r\nhost: nobody.weft.test\r\n\r\n").await;
    let mut answer = [0_u8; 1024];
    let read = stream.read(&mut answer).await.unwrap_or(0);
    (read > 0).then(|| String::from_utf8_lossy(&answer[..read]).lines().next().unwrap_or_default().to_owned())
}

/// The attack: one address opens connections and keeps them, until nobody else is let in.
#[tokio::test]
async fn connections_held_open_by_one_address_are_refused_past_its_part_and_those_it_has_are_served() {
    let (_dir, mut state) = router(2);
    state.connections.counts_itself = true;
    let state = Arc::new(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(crate::serving::serve_until(listener, Arc::clone(&state), Stop::never()));
    let mut held = Vec::new();
    for _ in 0..2 {
        let mut stream = TcpStream::connect(address).await.unwrap();
        assert!(ask(&mut stream).await.is_some());
        held.push(stream);
    }
    let mut third = TcpStream::connect(address).await.unwrap();
    assert_eq!(ask(&mut third).await, None);
    assert!(ask(&mut held[0]).await.is_some(), "what it has goes on being answered");
    held.pop();
    while open(&state) > 1 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let mut again = TcpStream::connect(address).await.unwrap();
    assert!(ask(&mut again).await.is_some());
    serving.abort();
}

/// The request a WebSocket began as is answered at once, and its connection lives on: hyper hands it over.
#[tokio::test]
async fn a_websocket_keeps_its_place_until_it_closes() {
    let (_dir, state) = router(1);
    let place = let_in(&state, ip("203.0.113.7")).unwrap();
    let (mut visitor, server) = tokio::io::duplex(4096);
    let (joined, socket) = tokio::sync::oneshot::channel();
    let joined = Arc::new(Mutex::new(Some(joined)));
    let service = hyper::service::service_fn(move |request: Request<Incoming>| {
        let joined = joined.lock().unwrap().take().unwrap();
        tokio::spawn(async move { drop(joined.send(hyper::upgrade::on(request).await.unwrap())) });
        let agreed = axum::http::Response::builder().status(101).header("connection", "upgrade");
        async { Ok::<_, Infallible>(agreed.header("upgrade", "websocket").body(Body::empty()).unwrap()) }
    });
    let serving = tokio::spawn(crate::serving::connection(
        Counted::new(server, place),
        service,
        Stop::never(),
        Waits::GIVEN.head,
    ));
    let asked = b"GET / HTTP/1.1\r\nhost: a\r\nconnection: upgrade\r\nupgrade: websocket\r\n\r\n";
    visitor.write_all(asked).await.unwrap();
    let socket = socket.await.unwrap();
    serving.await.unwrap();
    assert_eq!(open(&state), 1, "the request is answered, the connection open");
    drop(socket);
    assert_eq!(open(&state), 0);
}
