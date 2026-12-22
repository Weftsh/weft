use std::collections::BTreeSet;

use hickory_proto::op::{Message, MessageType, OpCode, Query};
use hickory_proto::rr::{DNSClass, Name};

use super::*;

fn authority() -> Authority {
    Authority::new(&["weft.app", "weft.page"], &["ns1.weft.sh", "ns2.weft.sh"]).unwrap()
}

fn zone(names: &[(&str, &[&str])]) -> Zone {
    names
        .iter()
        .map(|(name, at)| {
            ((*name).to_owned(), at.iter().map(|a| a.parse().unwrap()).collect::<BTreeSet<_>>())
        })
        .collect()
}

fn question(name: &str, kind: RecordType) -> Message {
    let mut query = Message::query();
    query.add_query(Query::query(Name::from_ascii(name).unwrap(), kind));
    query
}

fn with_edns(mut query: Message, payload: u16, version: u8) -> Message {
    let mut edns = Edns::new();
    edns.set_max_payload(payload).set_version(version);
    query.set_edns(edns);
    query
}

fn ask_over(query: &Message, zone: &Zone, transport: Transport) -> Message {
    ask_of(query, &Snapshot { zone, challenges: &Challenges::new(), serial: 7 }, transport)
}

fn ask_of(query: &Message, snapshot: &Snapshot<'_>, transport: Transport) -> Message {
    let bytes = answer(&query.to_vec().unwrap(), &authority(), snapshot, transport).unwrap();
    let reply = Message::from_vec(&bytes).unwrap();
    assert_eq!(reply.metadata.id, query.metadata.id);
    assert_eq!(reply.metadata.message_type, MessageType::Response);
    assert!(!reply.metadata.recursion_available, "it never recurses");
    reply
}

fn ask(query: &Message, zone: &Zone) -> Message {
    ask_over(query, zone, Transport::Udp)
}

fn addresses(reply: &Message) -> Vec<String> {
    reply
        .answers
        .iter()
        .map(|record| match &record.data {
            RData::A(a) => a.0.to_string(),
            RData::AAAA(aaaa) => aaaa.0.to_string(),
            other => format!("{other:?}"),
        })
        .collect()
}

/// The SOA a negative answer carries: its zone, primary, mailbox, serial and how long the answer holds.
fn negative_soa(reply: &Message) -> (String, String, String, u32, u32, u32) {
    let [record] = reply.authorities.as_slice() else { panic!("one SOA, got {:?}", reply.authorities) };
    let RData::SOA(soa) = &record.data else { panic!("an SOA, got {record:?}") };
    let (zone, primary, mailbox) = (record.name.to_ascii(), soa.mname.to_ascii(), soa.rname.to_ascii());
    (zone, primary, mailbox, soa.serial, soa.minimum, record.ttl)
}

#[test]
fn answers_a_published_name_with_the_addresses_of_the_kind_asked_for() {
    let zone = zone(&[("shop.weft.app", &["95.217.0.1", "95.217.0.2", "2a01:4f8::1"])]);
    let a = ask(&question("shop.weft.app.", RecordType::A), &zone);
    assert_eq!(a.metadata.response_code, ResponseCode::NoError);
    assert!(a.metadata.authoritative);
    assert_eq!(addresses(&a), ["95.217.0.1", "95.217.0.2"]);
    assert!(a.answers.iter().all(|r| r.ttl == 60 && r.dns_class == DNSClass::IN));
    assert_eq!(addresses(&ask(&question("shop.weft.app.", RecordType::AAAA), &zone)), ["2a01:4f8::1"]);
    assert_eq!(addresses(&ask(&question("shop.weft.app.", RecordType::ANY), &zone)).len(), 3);
}

#[test]
fn answers_in_the_letter_case_it_was_asked_in() {
    let zone = zone(&[("main--shop.weft.page", &["95.217.0.1"])]);
    let reply = ask(&question("MaIn--ShOp.WeFt.PaGe.", RecordType::A), &zone);
    assert_eq!(addresses(&reply), ["95.217.0.1"]);
    assert_eq!(reply.answers.first().map(|r| r.name.to_ascii()).as_deref(), Some("MaIn--ShOp.WeFt.PaGe."));
    assert_eq!(reply.queries, question("MaIn--ShOp.WeFt.PaGe.", RecordType::A).queries);
}

#[test]
fn says_no_such_name_for_a_name_nothing_runs_at_and_for_how_long() {
    let zone = zone(&[("shop.weft.app", &["95.217.0.1"])]);
    for name in ["gone.weft.app.", "a.shop.weft.app.", "gone--shop.weft.page."] {
        let reply = ask(&question(name, RecordType::A), &zone);
        assert_eq!(reply.metadata.response_code, ResponseCode::NXDomain, "{name}");
        assert!(reply.metadata.authoritative && reply.answers.is_empty());
    }
    let reply = ask(&question("gone.weft.app.", RecordType::A), &zone);
    let soa = ("weft.app.".into(), "ns1.weft.sh.".into(), "hostmaster.weft.app.".into(), 7, 60, 60);
    assert_eq!(negative_soa(&reply), soa);
}

#[test]
fn answers_a_name_with_no_record_of_the_kind_asked_for_with_nothing() {
    let zone = zone(&[("shop.weft.app", &["95.217.0.1"])]);
    for kind in [RecordType::AAAA, RecordType::MX, RecordType::TXT] {
        let reply = ask(&question("shop.weft.app.", kind), &zone);
        assert_eq!(reply.metadata.response_code, ResponseCode::NoError, "{kind}");
        assert!(reply.answers.is_empty(), "{kind}");
        assert_eq!(negative_soa(&reply).0, "weft.app.");
    }
}

#[test]
fn answers_for_its_domains_with_their_soa_and_name_servers() {
    let zone = zone(&[]);
    let soa = ask(&question("weft.page.", RecordType::SOA), &zone);
    let [record] = soa.answers.as_slice() else { panic!("{soa:?}") };
    let RData::SOA(data) = &record.data else { panic!("{record:?}") };
    assert_eq!(
        (data.mname.to_ascii(), data.rname.to_ascii()),
        ("ns1.weft.sh.".into(), "hostmaster.weft.page.".into())
    );
    let ns = ask(&question("weft.app.", RecordType::NS), &zone);
    let servers: Vec<String> = ns.answers.iter().map(|r| format!("{:?}", r.data)).collect();
    assert_eq!(servers.len(), 2);
    assert!(servers.iter().any(|s| s.contains("ns2.weft.sh")), "{servers:?}");
    assert!(ns.answers.iter().all(|r| r.ttl == 3600));
    let apex = ask(&question("weft.app.", RecordType::A), &zone);
    assert_eq!(apex.metadata.response_code, ResponseCode::NoError);
    assert!(apex.answers.is_empty(), "the domain itself points nowhere");
}

#[test]
fn refuses_anything_outside_its_domains_and_never_looks_it_up() {
    let zone = zone(&[("shop.weft.app", &["95.217.0.1"])]);
    for name in ["example.com.", "notweft.app.", "app.", "."] {
        let mut query = question(name, RecordType::A);
        query.metadata.recursion_desired = true;
        let reply = ask(&query, &zone);
        assert_eq!(reply.metadata.response_code, ResponseCode::Refused, "{name}");
        assert!(!reply.metadata.authoritative && reply.answers.is_empty() && reply.authorities.is_empty());
        assert!(reply.metadata.recursion_desired, "the flag is copied back, and nothing more");
    }
}

#[test]
fn refuses_other_classes_and_does_only_queries() {
    let zone = zone(&[("shop.weft.app", &["95.217.0.1"])]);
    let mut chaos = question("shop.weft.app.", RecordType::A);
    let mut asked = Query::query(Name::from_ascii("shop.weft.app.").unwrap(), RecordType::A);
    asked.set_query_class(DNSClass::CH);
    chaos.queries = vec![asked];
    assert_eq!(ask(&chaos, &zone).metadata.response_code, ResponseCode::Refused);
    let mut update = Message::new(41, MessageType::Query, OpCode::Update);
    update.add_query(Query::query(Name::from_ascii("shop.weft.app.").unwrap(), RecordType::SOA));
    assert_eq!(
        ask(&update, &zone).metadata.response_code,
        ResponseCode::NotImp,
        "nothing changes the zone over DNS"
    );
    let mut two = question("shop.weft.app.", RecordType::A);
    two.add_query(Query::query(Name::from_ascii("weft.app.").unwrap(), RecordType::NS));
    assert_eq!(ask(&two, &zone).metadata.response_code, ResponseCode::FormErr);
}

#[test]
fn answers_noise_with_a_format_error_and_a_reply_with_nothing() {
    let snapshot = Snapshot { zone: &Zone::new(), challenges: &Challenges::new(), serial: 1 };
    let noise = [0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0xff, 0xff];
    let reply = Message::from_vec(&answer(&noise, &authority(), &snapshot, Transport::Udp).unwrap()).unwrap();
    assert_eq!((reply.metadata.id, reply.metadata.response_code), (0x1234, ResponseCode::FormErr));
    assert_eq!(answer(&[0x12, 0x34, 0x01], &authority(), &snapshot, Transport::Udp), None, "no header");
    let mut noisy_reply = noise;
    noisy_reply[2] = 0x81;
    assert_eq!(answer(&noisy_reply, &authority(), &snapshot, Transport::Udp), None, "a broken reply");
    let mut reply = question("shop.weft.app.", RecordType::A);
    reply.metadata.message_type = MessageType::Response;
    assert_eq!(answer(&reply.to_vec().unwrap(), &authority(), &snapshot, Transport::Udp), None, "a reply");
}

#[test]
fn speaks_edns_version_0_to_a_resolver_that_does_and_says_so_to_one_asking_for_more() {
    let zone = zone(&[("shop.weft.app", &["95.217.0.1"])]);
    let plain = ask(&question("shop.weft.app.", RecordType::A), &zone);
    assert!(plain.edns.is_none(), "no OPT for a resolver that sent none");
    let edns = ask(&with_edns(question("shop.weft.app.", RecordType::A), 4096, 0), &zone);
    assert_eq!(edns.edns.as_ref().map(|e| (e.max_payload(), e.version())), Some((UDP_PAYLOAD, 0)));
    assert_eq!(addresses(&edns), ["95.217.0.1"]);
    let later = ask(&with_edns(question("shop.weft.app.", RecordType::A), 4096, 1), &zone);
    assert!(later.answers.is_empty());
    assert_eq!(later.edns.as_ref().map(Edns::rcode_high), Some(ResponseCode::BADVERS.high()));
}

#[test]
fn sends_a_large_answer_truncated_over_udp_and_whole_over_tcp() {
    let many: Vec<String> = (1..=50).map(|i| format!("95.217.0.{i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let zone = zone(&[("shop.weft.app", &many)]);
    let small = ask(&question("shop.weft.app.", RecordType::A), &zone);
    assert!(
        small.metadata.truncation && small.answers.is_empty(),
        "over 512 bytes, for a resolver with no EDNS"
    );
    let large = ask(&with_edns(question("shop.weft.app.", RecordType::A), 4096, 0), &zone);
    assert!(!large.metadata.truncation);
    assert_eq!(large.answers.len(), 50, "under the 1232 bytes EDNS allows");
    let tcp = ask_over(&question("shop.weft.app.", RecordType::A), &zone, Transport::Tcp);
    assert_eq!((tcp.metadata.truncation, tcp.answers.len()), (false, 50));
}

/// A query's bytes with the longest name there is and `questions` questions about it, the first spelling it and each
/// other pointing back at it: six bytes a question, which an encoder writes out again at 259.
fn many_questions(questions: u16, flags: u16, edns_version: Option<u8>) -> Vec<u8> {
    let additionals = u16::from(edns_version.is_some());
    let mut bytes: Vec<u8> =
        [7, flags, questions, 0, 0, additionals].into_iter().flat_map(u16::to_be_bytes).collect();
    for length in [63_u8, 63, 63, 61] {
        bytes.push(length);
        bytes.resize(bytes.len() + usize::from(length), b'a');
    }
    bytes.extend([0, 0, 1, 0, 1]);
    for _ in 1..questions {
        bytes.extend([0xC0, 12, 0, 1, 0, 1]);
    }
    if let Some(version) = edns_version {
        bytes.extend([0, 0, 41, 0x10, 0, 0, version, 0, 0, 0, 0]);
    }
    bytes
}

/// The address a datagram says it is from is its sender's word alone, so a refusal never carries more than was sent.
#[test]
fn sends_nobody_more_than_they_asked_with_whatever_is_wrong_with_the_query() {
    let snapshot = Snapshot { zone: &Zone::new(), challenges: &Challenges::new(), serial: 1 };
    let (query, update) = (0, u16::from(u8::from(OpCode::Update)) << 11);
    let asked = [
        ("many questions", many_questions(201, query, None), ResponseCode::FormErr),
        ("many questions, with EDNS", many_questions(201, query, Some(0)), ResponseCode::FormErr),
        ("an update", many_questions(201, update, None), ResponseCode::NotImp),
        ("no question", many_questions(0, query, None)[..12].to_vec(), ResponseCode::FormErr),
    ];
    for (what, request, refusal) in asked {
        for transport in [Transport::Udp, Transport::Tcp] {
            let reply = answer(&request, &authority(), &snapshot, transport).unwrap();
            assert!(reply.len() <= request.len().min(512), "{what}: {} for {}", reply.len(), request.len());
            assert_eq!(Message::from_vec(&reply).unwrap().metadata.response_code, refusal, "{what}");
        }
    }
    // The last kind of refusal, which EDNS spells in two parts: a version nobody speaks.
    let later = many_questions(201, query, Some(1));
    let reply = answer(&later, &authority(), &snapshot, Transport::Udp).unwrap();
    assert!(reply.len() <= 512, "a later EDNS: {} for {}", reply.len(), later.len());
    let one = many_questions(1, query, Some(0));
    let refused = answer(&one, &authority(), &snapshot, Transport::Udp).unwrap();
    assert_eq!(
        refused.len(),
        one.len(),
        "the longest name there is, refused and asked in one question, is echoed"
    );
}

#[test]
fn answers_a_challenge_with_each_of_its_values_and_nothing_else() {
    let (a, b) = ("a".repeat(43), "b".repeat(43));
    let at = "_acme-challenge.weft.page";
    let challenges = Challenges::from([(at.to_owned(), BTreeSet::from([a.clone(), b.clone()]))]);
    let snapshot = Snapshot { zone: &Zone::new(), challenges: &challenges, serial: 7 };
    let reply = ask_of(&question("_ACME-challenge.weft.page.", RecordType::TXT), &snapshot, Transport::Udp);
    assert_eq!(reply.metadata.response_code, ResponseCode::NoError);
    let values: Vec<String> = reply
        .answers
        .iter()
        .map(|record| {
            assert_eq!(record.name.to_ascii(), "_ACME-challenge.weft.page.", "as it was asked");
            assert_eq!(record.ttl, RECORD_TTL_SECONDS);
            match &record.data {
                RData::TXT(txt) => txt.to_string(),
                other => format!("{other:?}"),
            }
        })
        .collect();
    assert_eq!(values, [a, b]);
    let no_address =
        ask_of(&question("_acme-challenge.weft.page.", RecordType::A), &snapshot, Transport::Udp);
    assert_eq!(no_address.metadata.response_code, ResponseCode::NoError);
    assert!(no_address.answers.is_empty(), "a challenge has no address");
    let elsewhere =
        ask_of(&question("_acme-challenge.weft.app.", RecordType::TXT), &snapshot, Transport::Udp);
    assert_eq!(elsewhere.metadata.response_code, ResponseCode::NXDomain);
}
