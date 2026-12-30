//! An edge server's word for its visitors (decision 0167): a router whose table lists the edge server's key believes
//! a PROXY header from it only when that key signed it, for this router, lately; each forgery an app on the edge
//! server could send from its address is tried as that app would send it. Its plain requests go over the channel.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use weft_adapter_crypto::RouterKey;
use weft_adapter_fakes::TestCa;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::tests::{HOST, app, from, get, https, https_at, on, passes_shop, server, shop, visit};
use crate::crossing::tests::{HERE, THERE, key as kept, router_at, serve_there};
use crate::hop::HopKey;
use crate::peers::Peer;
use crate::{Forwarder, RouterState, proxy_v2, signed_pass};

/// A router's key, made in a folder of its own.
fn key() -> RouterKey {
    kept(&TempDir::new("router-edge-keys")).0
}

fn hop(key: &RouterKey) -> HopKey {
    HopKey::of(key).unwrap()
}

/// The second it is now, by the wall clock the routers here keep.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

/// The router shop runs behind, holding `own`, whose table names 127.0.0.1 an edge server whose router proves itself
/// with `edge`: its port, and its data.
async fn target(authority: &Arc<TestCa>, own: &RouterKey, edge: &RouterKey) -> (u16, TempDir) {
    let routers = [json!({"id": "srv_edge", "address": "127.0.0.1", "router_key": edge.public_key()})];
    let table = json!({"routes": [shop()], "forwarders": ["127.0.0.1"], "routers": routers});
    let dir = server(&table, Some(&app("srv_2").await));
    let own = hop(own);
    let port = https(&dir, authority, |_| Forwarder::plain(1).with_hop(own)).await;
    (port, dir)
}

#[tokio::test]
async fn believes_a_proxy_header_the_edge_servers_router_signed_for_this_one_and_closes_any_other() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (own, edge, stranger) = (key(), key(), key());
    let (port, _dir) = target(&authority, &own, &edge).await;
    let header = proxy_v2::header("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let signed = |by: &RouterKey, second: u64, to: &RouterKey| {
        signed_pass::sign(header.clone(), &hop(by), second, &to.public_key())
    };
    let now = now();
    let answer = get(from([127, 0, 0, 1], port).await, &authority, &signed(&edge, now, &own)).await;
    assert_eq!(answer.as_deref(), Ok("srv_2 | / | 198.51.100.7"), "signed by its router, for this one");
    // The router reads its own clock after `now` was read, a second later when one ticks between: a header said 301
    // seconds ahead of `now` is then 300 ahead of the router's, and believed. A minute past the bound either way is
    // stale whenever the router reads; the bound itself is held to the second in `signed_pass_tests.rs`.
    let forgeries = [
        (header.clone(), "unsigned, as an app on the edge server sends it from the server's address"),
        (signed(&stranger, now, &own), "signed with another key"),
        (signed(&edge, now, &stranger), "signed for another router"),
        (signed(&edge, now - 360, &own), "said six minutes ago"),
        (signed(&edge, now + 360, &own), "said six minutes ahead"),
    ];
    for (forged, what) in forgeries {
        let answer = get(from([127, 0, 0, 1], port).await, &authority, &forged).await;
        assert!(answer.is_err(), "{what}: the connection is closed, not {answer:?}");
    }
}

#[tokio::test]
async fn an_edge_servers_router_signs_each_connection_it_passes_for_the_router_it_passes_it_to() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (own, edge) = (key(), key());
    let (port, _target) = target(&authority, &own, &edge).await;
    let routers = [json!({"id": "srv_2", "address": "127.0.0.1", "router_key": own.public_key()})];
    let edge_dir = server(&json!({"routes": [], "edge": passes_shop(), "routers": routers}), None);
    let edge_port =
        https(&edge_dir, &Arc::new(TestCa::new().unwrap()), |_| on(port).with_hop(hop(&edge))).await;
    let answer = get(from([127, 0, 0, 2], edge_port).await, &authority, b"").await;
    // The visitor at 127.0.0.2 is the edge server's loopback: believed as the edge server itself.
    assert_eq!(answer.as_deref(), Ok("srv_2 | / | 127.0.0.1"), "signed for the router there, which took it");
    let unkeyed = server(&json!({"routes": [], "edge": passes_shop()}), None);
    let unkeyed = https(&unkeyed, &Arc::new(TestCa::new().unwrap()), |_| on(port).with_hop(hop(&edge))).await;
    let answer = get(from([127, 0, 0, 2], unkeyed).await, &authority, b"").await;
    assert!(answer.is_err(), "one its table lists no key for goes unsigned, and is closed there: {answer:?}");
}

#[test]
fn the_header_an_edge_server_writes_names_the_visitor_it_saw_signed_for_the_router_it_passes_to() {
    let (own, edge) = (key(), key());
    let routers = [json!({"id": "srv_2", "address": "127.0.0.1", "router_key": own.public_key()})];
    let dir = server(&json!({"routes": [], "edge": passes_shop(), "routers": routers}), None);
    let state = RouterState::new(dir.path()).with_forwarder(on(1).with_hop(hop(&edge)));
    let (visitor, reached) = ("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let header = super::said(&state, (visitor, reached), &Peer::now(&state, "127.0.0.1".parse().unwrap()));
    assert_eq!(proxy_v2::read(&header), Ok(Some((header.len(), Some(visitor)))));
    assert_eq!(signed_pass::check(&header, &edge.public_key(), &own.public_key(), now()), Ok(()));
    let unlisted = super::said(&state, (visitor, reached), &Peer::now(&state, "127.0.0.9".parse().unwrap()));
    assert_eq!(
        unlisted,
        proxy_v2::header(visitor, reached),
        "unsigned for a server its table lists no key for"
    );
}

#[tokio::test]
async fn sends_a_plain_request_on_over_the_channel_with_who_sent_it() {
    let (own, edge) = (key(), key());
    let routers = [json!({"id": "srv_edge", "address": HERE, "router_key": edge.public_key()})];
    let table = json!({"routes": [shop()], "forwarders": [HERE], "routers": routers});
    let target = server(&table, Some(&app("srv_2").await));
    let port = serve_there(&target, router_at(&target, 1, Some(&own))).await;
    let passes = json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": THERE}]});
    let routers = [json!({"id": "srv_2", "address": THERE, "router_key": own.public_key()})];
    let edge_dir = server(&json!({"routes": [], "edge": passes, "routers": routers}), None);
    let edge = router_at(&edge_dir, port, Some(&edge));
    let (status, body) = visit(&edge, "/cart", [198, 51, 100, 7]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_2 | /cart | 198.51.100.7"));
}

/// The third server's part in the edge came with a table, as did the word of it to the others, before the address moved
/// to it: its router passes a visitor on at once, and shop's router, whose table is from then, takes the connection.
#[tokio::test]
async fn takes_what_a_third_server_passes_on_by_a_table_from_before_the_address_moved_to_it() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (own, holder, third, partless) = (key(), key(), key(), key());
    let edge = [("srv_1", "127.0.0.8", &holder), ("srv_3", "127.0.0.1", &third)];
    let listed = edge.map(|(id, at, key)| json!({"id": id, "address": at, "router_key": key.public_key()}));
    let table = json!({"routes": [shop()], "forwarders": edge.map(|(_, at, _)| at),
                       "forwarding": listed, "routers": listed});
    let dir = server(&table, Some(&app("srv_2").await));
    let port = https(&dir, &authority, |_| Forwarder::plain(1).with_hop(hop(&own))).await;

    let routers = [json!({"id": "srv_2", "address": "127.0.0.1", "router_key": own.public_key()})];
    let third_dir = server(&json!({"routes": [], "edge": passes_shop(), "routers": routers}), None);
    let passing =
        https(&third_dir, &Arc::new(TestCa::new().unwrap()), |_| on(port).with_hop(hop(&third))).await;
    let answer = get(from([127, 0, 0, 2], passing).await, &authority, b"").await;
    assert_eq!(answer.as_deref(), Ok("srv_2 | / | 127.0.0.1"), "passed on whole, and taken");

    let header = proxy_v2::header("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let signed = |by: &RouterKey| signed_pass::sign(header.clone(), &hop(by), now(), &own.public_key());
    let answer = get(from([127, 0, 0, 1], port).await, &authority, &signed(&third)).await;
    assert_eq!(answer.as_deref(), Ok("srv_2 | / | 198.51.100.7"), "for the visitor it names");
    for (at, by, what) in [
        ([127, 0, 0, 1], &holder, "from the third server, signed with the holder's key"),
        ([127, 0, 0, 8], &third, "from the holder, signed with the third server's key"),
        ([127, 0, 0, 9], &partless, "from a server with no part in the edge, signed with its own key"),
        (
            [127, 0, 0, 9],
            &third,
            "from a server with no part in the edge, signed with the third server's key",
        ),
    ] {
        let answer = get(from(at, port).await, &authority, &signed(by)).await;
        assert!(answer.is_err(), "{what}: the connection is closed, not {answer:?}");
    }
}

/// Two servers with a part in the edge, each of whose tables says that shop runs on the other: a visitor who reaches
/// one at its own address is passed on once, and answered there, by the build it still has.
#[tokio::test]
async fn passes_a_visitor_on_once_where_two_servers_each_say_the_app_runs_on_the_other() {
    let authority = Arc::new(TestCa::new().unwrap());
    let (first, second) = (key(), key());
    let passes = |to: &str| json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": to}]});
    let listed = |id: &str, at: &str, key: &RouterKey| {
        [json!({"id": id, "address": at, "router_key": key.public_key()})]
    };
    // Each connects to the other from 127.0.0.1, where a machine's own addresses are reached from.
    let named = listed("srv_1", "127.0.0.1", &first);
    let table = json!({"routes": [shop()], "edge": passes("127.0.0.1"), "forwarders": ["127.0.0.1"],
                       "forwarding": named, "routers": named});
    let there = server(&table, Some(&app("srv_2").await));
    let other = listed("srv_2", "127.0.0.3", &second);
    let table = json!({"routes": [shop()], "edge": passes("127.0.0.3"), "forwarders": ["127.0.0.3"],
                       "forwarding": other, "routers": other});
    let here = server(&table, Some(&app("srv_1").await));
    let port = https(&here, &authority, |port| on(port).with_hop(hop(&first))).await;
    let at = std::net::SocketAddr::from(([127, 0, 0, 3], port));
    https_at(&there, &authority, |port| on(port).with_hop(hop(&second)), at).await;
    let limit = Limit::of(Duration::from_secs(10));
    let answer = limit.wait_for(async { get(from([127, 0, 0, 2], port).await, &authority, b"").await });
    let answer = answer.await.expect("the connection went round and round");
    assert_eq!(answer.as_deref(), Ok("srv_2 | / | 127.0.0.1"));
}

/// Whom a router's table lists at 127.0.0.1, where the servers here connect from: nobody, or an edge server whose router
/// signs with `key`, or one from before keys.
fn lists(listed: bool, key: Option<&RouterKey>) -> Value {
    let there =
        json!({"id": "srv_edge", "address": "127.0.0.1", "router_key": key.map(RouterKey::public_key)});
    let named = if listed { vec![there] } else { Vec::new() };
    let forwarders = if listed { vec!["127.0.0.1"] } else { Vec::new() };
    json!({"routes": [shop()], "forwarders": forwarders, "forwarding": named})
}

/// What visitors get whom an edge server passes on with each of `headers`, by a router whose table is `tables[0]` at the
/// header's first byte and `tables[1]` once the rest of it is there.
async fn across(tables: [&Value; 2], own: &RouterKey, headers: [&[u8]; 2]) -> [Result<String, String>; 2] {
    let authority = Arc::new(TestCa::new().unwrap());
    let dir = server(tables[0], Some(&app("srv_2").await));
    let port = https(&dir, &authority, |_| Forwarder::plain(1).with_hop(hop(own))).await;
    let mut begun = Vec::new();
    for header in headers {
        let mut stream = from([127, 0, 0, 1], port).await;
        stream.write_all(&header[..1]).await.unwrap();
        begun.push((stream, &header[1..]));
    }
    // Long enough for the router to read the first byte and look for who sent it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    std::fs::write(dir.path().join("routes.json"), tables[1].to_string()).unwrap();
    let mut answers = Vec::new();
    for (stream, rest) in begun {
        answers.push(get(stream, &authority, rest).await);
    }
    answers.try_into().unwrap()
}

/// `TableLooks.tla`, `UnsignedOnlyWithoutAKey`: the table there is once the whole header is says both whether its sender
/// is listed and with which key.
#[tokio::test]
async fn judges_a_header_by_the_one_table_there_is_once_the_whole_of_it_came() {
    let (own, edge) = (key(), key());
    let header = proxy_v2::header("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let (keyed, keyless, unlisted) = (lists(true, Some(&edge)), lists(true, None), lists(false, None));
    let mut only_a_router = unlisted.clone();
    only_a_router["routers"] = keyed["forwarding"].clone();
    let and_another = |table: &Value| {
        let mut table = table.clone();
        table["forwarders"] = json!(["127.0.0.1", "127.0.0.8"]);
        table["forwarding"].as_array_mut().unwrap().push(json!({"id": "srv_8", "address": "127.0.0.8"}));
        table
    };
    let (keyed_still, keyless_still) = (and_another(&keyed), and_another(&keyless));
    for (what, before, after, unsigned_in, signed_in) in [
        ("listed with a key, then not listed", &keyed, &unlisted, false, false),
        ("listed with a key, then only one of the team's routers", &keyed, &only_a_router, false, false),
        ("listed with no key, then not listed", &keyless, &unlisted, false, false),
        ("listed with no key, then with one", &keyless, &keyed, false, true),
        ("listed with a key in both", &keyed, &keyed_still, false, true),
        ("listed with no key in both", &keyless, &keyless_still, true, true),
    ] {
        let signed = signed_pass::sign(header.clone(), &hop(&edge), now(), &own.public_key());
        let [unsigned, signed] = across([before, after], &own, [&header, &signed]).await;
        for (sent, answer, let_in) in [("unsigned", unsigned, unsigned_in), ("signed", signed, signed_in)] {
            let visitor = let_in.then_some("srv_2 | / | 198.51.100.7");
            assert_eq!(answer.as_deref().ok(), visitor, "{what}, {sent}: {answer:?}");
        }
    }
}

#[tokio::test]
async fn says_whom_it_closed_once_where_the_table_lists_them_no_more_when_the_whole_header_came() {
    let (own, edge) = (key(), key());
    let header = proxy_v2::header("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let logs = TempDir::new("router-edge-log");
    let file = Arc::new(std::fs::File::create(logs.path().join("log")).unwrap());
    let log = tracing_subscriber::fmt().with_ansi(false).with_writer(file).finish();
    let _kept = weft_testkit::heard_while_kept(log);
    let tables = [&lists(true, Some(&edge)), &lists(false, None)];
    let answers = across(tables, &own, [&header, &header]).await;
    assert!(answers.iter().all(Result::is_err), "{answers:?}");
    let written = std::fs::read_to_string(logs.path().join("log")).unwrap();
    let closed: Vec<&str> = written.lines().filter(|line| line.contains("closed a connection")).collect();
    assert_eq!(closed.len(), 1, "once a minute, however many come: {written}");
    assert!(closed[0].contains("by a server the table does not list peer=127.0.0.1"), "{written}");
}
