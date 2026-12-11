use std::net::Ipv4Addr;
use std::str::FromStr;

use hickory_proto::op::MessageType;
use hickory_proto::rr::Record;
use hickory_proto::rr::rdata::{A, AAAA, CNAME, TXT};
use weft_testkit::domain_check::{CANNED_LONG_TXT, CannedAnswer, canned_name, canned_txt};

use super::*;

/// The reply a recursive resolver gives for `query`, from the contract's canned names.
fn canned_reply(query: &Message) -> Message {
    let mut reply = Message::response(query.metadata.id, query.metadata.op_code);
    reply.metadata.message_type = MessageType::Response;
    reply.metadata.recursion_desired = query.metadata.recursion_desired;
    reply.metadata.recursion_available = true;
    reply.queries.clone_from(&query.queries);
    let Some(question) = query.queries.first() else { return reply };
    let txt = canned_txt(&question.name().to_ascii());
    if question.query_type() == RecordType::TXT && !txt.is_empty() {
        for value in txt {
            reply.add_answer(Record::from_rdata(question.name().clone(), 60, RData::TXT(as_strings(value))));
        }
        return reply;
    }
    let Some(canned) = canned_name(&question.name().to_ascii()) else {
        reply.metadata.response_code = ResponseCode::NXDomain;
        return reply;
    };
    match canned.answer {
        CannedAnswer::NoSuchName => reply.metadata.response_code = ResponseCode::NXDomain,
        CannedAnswer::Failure => reply.metadata.response_code = ResponseCode::ServFail,
        CannedAnswer::Records => {
            let mut owner = question.name().clone();
            for alias in canned.aliases {
                let target = Name::from_str(alias).unwrap();
                reply.add_answer(Record::from_rdata(owner, 60, RData::CNAME(CNAME(target.clone()))));
                owner = target;
            }
            let data: Vec<RData> = match question.query_type() {
                RecordType::A => canned.v4.iter().map(|a| RData::A(A(a.parse().unwrap()))).collect(),
                RecordType::AAAA => canned.v6.iter().map(|a| RData::AAAA(AAAA(a.parse().unwrap()))).collect(),
                _ => Vec::new(),
            };
            for data in data {
                reply.add_answer(Record::from_rdata(owner.clone(), 60, data));
            }
        }
    }
    reply
}

/// `value` as a TXT record holds it: strings of at most 255 bytes each.
fn as_strings(value: &str) -> TXT {
    TXT::try_new(value.as_bytes().chunks(255).map(<[u8]>::to_vec)).unwrap()
}

/// A recursive resolver on 127.0.0.1 answering the contract's canned names over UDP, for the life of the test.
async fn canned_resolver() -> (StubResolver, tokio::task::JoinHandle<()>) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = socket.local_addr().unwrap();
    let serving = tokio::spawn(async move {
        let mut buffer = vec![0_u8; 4096];
        while let Ok((length, from)) = socket.recv_from(&mut buffer).await {
            let Ok(query) = Message::from_vec(&buffer[..length]) else { continue };
            let reply = canned_reply(&query).to_vec().unwrap();
            let _ = socket.send_to(&reply, from).await;
        }
    });
    (StubResolver::at(address), serving)
}

struct Stop(tokio::task::JoinHandle<()>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn make() -> (StubResolver, Stop) {
    let (resolver, serving) = canned_resolver().await;
    (resolver, Stop(serving))
}

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

weft_testkit::domain_resolver_contract!(async make(), run);

#[test]
fn keeps_the_chain_of_a_name_whose_alias_does_not_exist_yet() {
    // A domain pointed at production's own name before production runs anywhere: the alias is there, its target is not.
    let asked = Name::from_str("www.shop.example").unwrap();
    let mut reply = Message::response(1, hickory_proto::op::OpCode::Query);
    reply.metadata.response_code = ResponseCode::NXDomain;
    let target = Name::from_str("shop.weft.test").unwrap();
    reply.add_answer(Record::from_rdata(asked.clone(), 60, RData::CNAME(CNAME(target))));
    assert_eq!(answered(&asked, &Ok(reply)), Ok((vec!["shop.weft.test".to_owned()], Vec::new())));
}

#[test]
fn takes_a_chain_that_loops_as_no_longer_than_its_limit() {
    let asked = Name::from_str("a.example").unwrap();
    let other = Name::from_str("b.example").unwrap();
    let mut reply = Message::response(1, hickory_proto::op::OpCode::Query);
    reply.add_answer(Record::from_rdata(asked.clone(), 60, RData::CNAME(CNAME(other.clone()))));
    reply.add_answer(Record::from_rdata(other, 60, RData::CNAME(CNAME(asked.clone()))));
    let (aliases, addresses) = read(&asked, &reply);
    assert_eq!(aliases.len(), MOST_ALIASES);
    assert!(addresses.is_empty());
}

#[test]
fn reads_the_txt_values_at_the_end_of_a_names_aliases() {
    let asked = Name::from_str("_weft.www.shop.example").unwrap();
    let target = Name::from_str("proofs.dns.example").unwrap();
    let mut reply = Message::response(1, hickory_proto::op::OpCode::Query);
    reply.add_answer(Record::from_rdata(asked.clone(), 60, RData::CNAME(CNAME(target.clone()))));
    reply.add_answer(Record::from_rdata(target, 60, RData::TXT(as_strings(CANNED_LONG_TXT))));
    let other = Name::from_str("elsewhere.example").unwrap();
    reply.add_answer(Record::from_rdata(other, 60, RData::TXT(as_strings("not this one's"))));
    assert_eq!(as_strings(CANNED_LONG_TXT).txt_data.len(), 2, "the value takes two strings");
    assert_eq!(read_txt(&asked, &reply), [CANNED_LONG_TXT.to_owned()]);
}

#[test]
fn asks_the_first_nameserver_the_system_names() {
    let conf =
        "# made by systemd-resolved\noptions edns0\nnameserver 127.0.0.53\nnameserver 1.1.1.1\nsearch .\n";
    assert_eq!(StubResolver::from_resolv_conf(conf).unwrap().server(), "127.0.0.53:53".parse().unwrap());
    let v6 = "nameserver fe80::1%eth0\n";
    assert_eq!(StubResolver::from_resolv_conf(v6).unwrap().server(), "[fe80::1]:53".parse().unwrap());
    assert!(StubResolver::from_resolv_conf("search example.com\n").is_err());
}

#[test]
fn says_the_resolver_did_not_answer_when_nothing_listens() {
    run(async {
        // Nothing answers DNS on port 9 here.
        let resolver = StubResolver::at("127.0.0.1:9".parse().unwrap());
        let found = resolver.resolve("www.shop.example").await;
        assert!(matches!(&found, Err(why) if why.contains("127.0.0.1:9")), "{found:?}");
    });
}
