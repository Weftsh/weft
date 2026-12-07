use std::collections::BTreeSet;
use std::net::IpAddr;

use hickory_proto::op::{Message, Query};
use hickory_proto::rr::{Name, RecordType};
use weft_ports::Dns;

use super::*;
use crate::{Answered, Authority, ask, ask_txt};

async fn serving() -> (NameServer, Serving) {
    let server = NameServer::new(Authority::new(&["weft.app", "weft.page"], &["ns1.weft.sh"]).unwrap());
    let at: BTreeSet<IpAddr> = ["95.217.0.1".parse().unwrap(), "2a01:4f8::1".parse().unwrap()].into();
    server.publish("shop.weft.app", &at).await.unwrap();
    let serving = server.serve(([127, 0, 0, 1], 0).into()).await.unwrap();
    (server, serving)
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

#[tokio::test]
async fn answers_question_after_question_on_one_tcp_connection() {
    let (_server, serving) = serving().await;
    let mut stream = TcpStream::connect(serving.address).await.unwrap();
    for kind in [RecordType::A, RecordType::AAAA] {
        let mut query = Message::query();
        query.add_query(Query::query(Name::from_ascii("shop.weft.app.").unwrap(), kind));
        let bytes = query.to_vec().unwrap();
        let length = u16::try_from(bytes.len()).unwrap().to_be_bytes();
        stream.write_all(&[length.as_slice(), &bytes].concat()).await.unwrap();
        let mut length = [0_u8; 2];
        stream.read_exact(&mut length).await.unwrap();
        let mut reply = vec![0_u8; usize::from(u16::from_be_bytes(length))];
        stream.read_exact(&mut reply).await.unwrap();
        let reply = Message::from_vec(&reply).unwrap();
        assert_eq!((reply.metadata.id, reply.answers.len()), (query.metadata.id, 1), "{kind}");
    }
}

#[tokio::test]
async fn takes_the_same_port_for_udp_and_tcp() {
    let (_server, serving) = serving().await;
    assert!(TcpStream::connect(serving.address).await.is_ok());
    assert!(UdpSocket::bind(serving.address).await.is_err(), "UDP is taken on that port");
}
