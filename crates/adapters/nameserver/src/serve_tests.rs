use std::collections::BTreeSet;
use std::net::IpAddr;

use hickory_proto::op::{Message, Query};
use hickory_proto::rr::{Name, RecordType};
use weft_ports::Dns;
use weft_testkit::time_that_ran::Limit;

use tokio::net::TcpSocket;

use super::*;
use crate::{Answered, Authority, ask, ask_txt};

/// A name server's two loops, run until this is dropped.
struct Running {
    address: SocketAddr,
    _loops: JoinSet<()>,
}

async fn serving() -> (NameServer, Running) {
    serving_within(LIMITS).await
}

async fn serving_within(limits: Limits) -> (NameServer, Running) {
    let server = NameServer::new(Authority::new(&["weft.app", "weft.page"], &["ns1.weft.sh"]).unwrap());
    let at: BTreeSet<IpAddr> = ["95.217.0.1".parse().unwrap(), "2a01:4f8::1".parse().unwrap()].into();
    server.publish("shop.weft.app", &at).await.unwrap();
    let Serving { address, udp, tcp } =
        server.serve_within(([127, 0, 0, 1], 0).into(), limits).await.unwrap();
    (server, Running { address, _loops: JoinSet::from_iter([udp, tcp]) })
}

#[tokio::test]
async fn answers_a_resolver_over_udp() {
    let (server, serving) = serving().await;
    let addresses = vec!["95.217.0.1".parse().unwrap(), "2a01:4f8::1".parse().unwrap()];
    assert_eq!(ask(serving.address, "shop.weft.app").await.unwrap(), Answered::Addresses(addresses));
    assert_eq!(ask(serving.address, "gone.weft.app").await.unwrap(), Answered::NoSuchName);
    assert_eq!(ask(serving.address, "example.com").await.unwrap(), Answered::Refused);
    server.publish("gone.weft.app", &["95.217.0.9".parse().unwrap()].into()).await.unwrap();
    let published = Answered::Addresses(vec!["95.217.0.9".parse().unwrap()]);
    assert_eq!(
        ask(serving.address, "gone.weft.app").await.unwrap(),
        published,
        "answered as soon as it is published"
    );
}

#[tokio::test]
async fn answers_a_challenges_values_as_an_authority_asks_for_them() {
    let (server, serving) = serving().await;
    let at = "_acme-challenge.weft.page";
    assert_eq!(ask_txt(serving.address, at).await.unwrap(), Vec::<String>::new());
    // Two values shaped as ACME's: 32 bytes each, in base64url.
    let (a, b) = ("A".repeat(43), format!("{}A", "B".repeat(42)));
    server.add_challenge(at, &a).await.unwrap();
    server.add_challenge(at, &b).await.unwrap();
    assert_eq!(ask_txt(serving.address, at).await.unwrap(), [a.clone(), b]);
    server.remove_challenge(at, &a).await.unwrap();
    assert_eq!(ask_txt(serving.address, at).await.unwrap().len(), 1);
    assert_eq!(
        ask_txt(serving.address, "shop.weft.app").await.unwrap(),
        Vec::<String>::new(),
        "no TXT there"
    );
}

/// Asks for `shop.weft.app`'s `kind` on `stream`: the reply, or nothing when the server has closed it.
async fn asked_on(stream: &mut TcpStream, kind: RecordType) -> Option<Message> {
    let mut query = Message::query();
    query.add_query(Query::query(Name::from_ascii("shop.weft.app.").unwrap(), kind));
    let bytes = query.to_vec().unwrap();
    let length = u16::try_from(bytes.len()).unwrap().to_be_bytes();
    stream.write_all(&[length.as_slice(), &bytes].concat()).await.ok()?;
    let mut length = [0_u8; 2];
    stream.read_exact(&mut length).await.ok()?;
    let mut reply = vec![0_u8; usize::from(u16::from_be_bytes(length))];
    stream.read_exact(&mut reply).await.ok()?;
    let reply = Message::from_vec(&reply).unwrap();
    assert_eq!(reply.metadata.id, query.metadata.id);
    Some(reply)
}

#[tokio::test]
async fn answers_question_after_question_on_one_tcp_connection() {
    let (_server, serving) = serving().await;
    let mut stream = TcpStream::connect(serving.address).await.unwrap();
    for kind in [RecordType::A, RecordType::AAAA] {
        assert_eq!(asked_on(&mut stream, kind).await.unwrap().answers.len(), 1, "{kind}");
    }
}

/// A resolver told to come back over TCP finds a connection free, whatever one other host does.
#[tokio::test]
async fn answers_a_resolver_while_another_host_holds_all_the_connections_it_can() {
    let (_server, serving) = serving_within(Limits { connections: 4, each_host: 2, ..LIMITS }).await;
    let mut held = Vec::new();
    for _ in 0..4 {
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind(([127, 0, 0, 2], 0).into()).unwrap();
        held.push(socket.connect(serving.address).await.unwrap());
    }
    let mut answered = 0;
    for stream in &mut held {
        answered += usize::from(asked_on(stream, RecordType::A).await.is_some());
    }
    assert_eq!(answered, 2, "as many as one host is given");
    let mut resolver = TcpStream::connect(serving.address).await.unwrap();
    assert!(asked_on(&mut resolver, RecordType::A).await.is_some(), "another host's is taken and answered");
    // One it lets go of is one it may have again.
    drop(held);
    let within = Duration::from_secs(60);
    let limit = Limit::of(within);
    loop {
        let last = limit.is_over();
        let socket = TcpSocket::new_v4().unwrap();
        socket.bind(([127, 0, 0, 2], 0).into()).unwrap();
        let mut again = socket.connect(serving.address).await.unwrap();
        if asked_on(&mut again, RecordType::A).await.is_some() {
            return;
        }
        assert!(
            !last,
            "a host that closed its connections is given no other in {within:?}: the last was closed"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn closes_a_connection_held_too_long_however_much_is_asked_on_it() {
    let life = Duration::from_millis(100);
    let (_server, serving) = serving_within(Limits { life, ..LIMITS }).await;
    let mut stream = TcpStream::connect(serving.address).await.unwrap();
    let asking = async {
        while asked_on(&mut stream, RecordType::A).await.is_some() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let closed = Limit::of(IDLE / 2).wait_for(asking).await;
    assert!(closed.is_ok(), "closed long before it would be for being quiet");
}

#[test]
fn counts_a_host_by_all_the_addresses_it_can_choose_from() {
    let of = |text: &str| host(text.parse().unwrap()).to_string();
    assert_eq!(of("2001:db8:1:2:aaaa::1"), of("2001:db8:1:2:bbbb::2"));
    assert_ne!(of("2001:db8:1:2::1"), of("2001:db8:1:3::1"));
    assert_eq!(of("::ffff:95.217.0.1"), "95.217.0.1", "an IPv4 host on a socket that takes both");
    assert_ne!(of("95.217.0.1"), of("95.217.0.2"));
}

#[tokio::test]
async fn takes_the_same_port_for_udp_and_tcp() {
    let (_server, serving) = serving().await;
    assert!(TcpStream::connect(serving.address).await.is_ok());
    assert!(UdpSocket::bind(serving.address).await.is_err(), "UDP is taken on that port");
}
