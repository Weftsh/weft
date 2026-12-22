//! One address holding connections open: held to its part of the control plane's, and nobody else to anything.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

/// A control plane one address may hold `most` connections to, behind the proxies at 198.51.100.0/24.
fn callers(most: usize) -> Callers {
    let proxies = vec![IpNet::parse("198.51.100.0/24").unwrap()];
    Callers { shares: Shares::at_most(most), proxies, counts_itself: false }
}

/// An agent has seven loops that call, two of them held for as long as the control plane has nothing for them, and keeps
/// a few connections for its next calls: eight a server, for a thousand servers in one building.
#[test]
fn a_thousand_servers_behind_one_address_all_keep_their_calls_open() {
    let callers = Callers { shares: Shares::within(65_536), proxies: Vec::new(), counts_itself: false };
    let office: Vec<_> = (0..8_000).filter_map(|_| callers.let_in(ip("203.0.113.7"))).collect();
    assert_eq!(office.len(), 8_000);
    let more: Vec<_> = (0..65_536).map_while(|_| callers.let_in(ip("203.0.113.7"))).collect();
    assert!(office.len() + more.len() <= 65_536 / 8, "most are left for everyone else");
}

#[test]
fn an_address_over_its_part_is_closed_and_every_other_is_let_in() {
    let callers = callers(2);
    let held = [callers.let_in(ip("203.0.113.7")).unwrap(), callers.let_in(ip("203.0.113.7")).unwrap()];
    assert!(callers.let_in(ip("203.0.113.7")).is_none());
    assert!(callers.let_in(ip("::ffff:203.0.113.7")).is_none(), "the same, as a dual-stack socket has it");
    let other = callers.let_in(ip("203.0.113.8")).unwrap();
    drop(held);
    let back = callers.let_in(ip("203.0.113.7")).expect("what ended made room");
    let here: Vec<_> = (1..=3).filter_map(|n| callers.let_in(ip(&format!("2001:db8:0:1::{n}")))).collect();
    assert_eq!(here.len(), 2, "an IPv6 host is given a whole /64");
    assert!(callers.let_in(ip("2001:db8:0:2::1")).is_some());
    drop((other, back, here));
    assert_eq!(callers.shares.open(), 0, "and nothing is left counted");
}

#[test]
fn a_proxy_in_front_is_never_closed() {
    let callers = callers(1);
    let proxies = [
        ("127.0.0.1", "one on this server"),
        ("::1", "the same"),
        ("198.51.100.9", "one the operator named"),
        ("::ffff:198.51.100.9", "the same, on a dual-stack socket"),
        ("162.158.10.1", "Cloudflare"),
    ];
    for (address, who) in proxies {
        let held: Vec<_> = (0..5).filter_map(|_| callers.let_in(ip(address))).collect();
        assert_eq!(held.len(), 5, "{who}");
    }
}

/// A connection that asked for `path`.
async fn asking(address: SocketAddr, path: &str) -> TcpStream {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let asked = format!("GET {path} HTTP/1.1\r\nhost: weft.test\r\n\r\n");
    let _written = stream.write_all(asked.as_bytes()).await;
    stream
}

/// The first line of what is answered next, or none when the connection was closed.
async fn answer(stream: &mut TcpStream) -> Option<String> {
    let mut read = [0_u8; 1024];
    let length = stream.read(&mut read).await.unwrap_or(0);
    (length > 0).then(|| String::from_utf8_lossy(&read[..length]).lines().next().unwrap().to_owned())
}

/// The attack: one address opens connections and keeps them, until no agent or person is let in.
#[tokio::test]
async fn connections_held_open_by_one_address_are_refused_past_its_part_and_those_it_has_are_served() {
    let held = || async {
        tokio::time::sleep(Duration::from_secs(300)).await;
        "at last"
    };
    let app = Router::new().route("/", get(|| async { "answered" })).route("/held", get(held));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let callers = Callers { counts_itself: true, ..callers(2) };
    let serving = tokio::spawn(crate::serving::serve(listener, app, callers, std::future::pending()));
    let claim = asking(address, "/held").await;
    let mut person = asking(address, "/").await;
    assert_eq!(answer(&mut person).await.as_deref(), Some("HTTP/1.1 200 OK"));
    assert_eq!(answer(&mut asking(address, "/").await).await, None, "the third");
    person.write_all(b"GET / HTTP/1.1\r\nhost: weft.test\r\n\r\n").await.unwrap();
    assert!(answer(&mut person).await.is_some(), "what it has goes on being answered");
    drop(claim);
    while answer(&mut asking(address, "/").await).await.is_none() {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    serving.abort();
}
