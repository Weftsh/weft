//! `RouterState`'s choice of a replica as upstreams.json changes under it.

use std::sync::mpsc;
use std::time::Duration;

use weft_contracts::{HostRoute, RouteEnvironment, Upstreams};
use weft_testkit::time_that_ran::Limit;

use super::{Loaded, RouterState};

/// Looks at `state`'s table with `look` on a thread of its own while another caller reads a change, or would: what it
/// found, or nothing when it waited for that caller.
pub(crate) fn while_another_reads<R: Send>(
    state: &RouterState,
    look: impl FnOnce() -> R + Send,
) -> Option<R> {
    let reading = state.routes.hold_reading();
    let (sent, found) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(move || sent.send(look()));
        let found = Limit::of(Duration::from_secs(5)).recv(&found).ok();
        drop(reading);
        found
    })
}

/// What `look`, begun while another caller reads the change last written to `state`'s table, finds in the end.
pub(crate) fn once_another_has_read<R: Send>(state: &RouterState, look: impl FnOnce() -> R + Send) -> R {
    let reading = state.routes.hold_reading();
    let (before, within) = (state.routes.waited(), Limit::of(Duration::from_secs(5)));
    let (sent, found) = mpsc::channel();
    std::thread::scope(|scope| {
        let looking = scope.spawn(move || sent.send(look()));
        // Let go of before the look waits for it, the reading would be the look's own: it would find the change at once.
        while state.routes.waited() == before && !looking.is_finished() && !within.is_over() {
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(reading);
        found.recv().unwrap()
    })
}

/// `answer`, waited for on a thread and a runtime of its own: what a look above gives of one that is async.
pub(crate) fn waited_for<R: Send>(answer: impl Future<Output = R> + Send) -> R {
    let runtime = || tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    std::thread::scope(|scope| scope.spawn(|| runtime().block_on(answer)).join().unwrap())
}

fn route() -> HostRoute {
    HostRoute {
        host: "shop.weft.test".into(),
        project: "shop".into(),
        revision: "rev_1".into(),
        environment: RouteEnvironment::Production,
        freeze_after_seconds: Some(60),
        moving: None,
        spread_from: None,
        memory_mb: None,
        runs_as_production: false,
        servers: Vec::new(),
        published: Vec::new(),
    }
}

/// A frozen app's held requests are all let go at once when it wakes (decision 0017). One of them reads the
/// upstreams.json that names its new replica; the others, which looked while it read, were handed the contents
/// before: no replica, which answered "This app is starting", or, where the router had not read upstreams.json
/// since the app froze, the replica stopped as it froze, which refused the connection (a 502). Both were found by
/// the load suite's wake storms (decision 0118).
#[test]
fn a_request_let_go_as_the_app_wakes_finds_the_replica_another_is_reading() {
    // Equal-length replica strings (`…41000` / `…41001`) plus a same-second mtime used to leave `fresh` on the
    // held table: the stamp includes the inode, and the write renames in as the agent does (`whole::write`).
    for before in ["", r#""127.0.0.1:41000""#] {
        let dir = weft_testkit::TempDir::new("router-state");
        let state = RouterState::new(dir.path());
        let route = route();
        let key = Upstreams::key(&route.project, &route.revision);
        let upstreams = dir.path().join("upstreams.json");
        let write = |replicas: &str, generation: u64| {
            let json = format!(r#"{{"upstreams": {{"{key}": [{replicas}]}}, "generation": {generation}}}"#);
            crate::whole::write(&upstreams, json.as_bytes()).unwrap();
        };
        write(before, 1);
        let matched = state.load.matching(&key);
        drop(state.send_to_replica(&route, &matched));

        write(r#""127.0.0.1:41001""#, 2);
        let reading = state.upstreams.hold_reading();
        let (sent, answer) = mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let matched = state.load.matching(&key);
                sent.send(state.send_to_replica(&route, &matched).map(|(address, _)| address)).unwrap();
            });
            // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which it must not come yet.
            let early = answer.recv_timeout(Duration::from_millis(200));
            drop(reading);
            let chosen = early.unwrap_or_else(|_| answer.recv().unwrap());
            assert_eq!(
                chosen.as_deref(),
                Some("127.0.0.1:41001"),
                "the replica the change names, before: [{before}]"
            );
        });
    }
}

/// A name a change to routes.json adds is found by a request that looks while another reads the change. The
/// contents before it lack the name, and told the visitors who arrived together just after a first deploy "No app
/// is deployed" (2 of 20 in a features run), while the rest of them reached the app.
#[test]
fn a_request_finds_the_name_a_change_another_is_reading_adds() {
    let dir = weft_testkit::TempDir::new("router-state");
    let state = RouterState::new(dir.path());
    let routes = dir.path().join("routes.json");
    std::fs::write(&routes, r#"{"routes": []}"#).unwrap();
    assert!(state.match_route("shop.weft.test", false).is_err(), "nothing is deployed yet");

    std::fs::write(&routes, serde_json::json!({ "routes": [route()] }).to_string()).unwrap();
    let reading = state.routes.hold_reading();
    let (sent, answer) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let found = state.match_route("shop.weft.test", false).ok().map(|(route, ..)| route.host);
            sent.send(found).unwrap();
        });
        // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which it must not come yet.
        let early = answer.recv_timeout(Duration::from_millis(200));
        drop(reading);
        let found = early.unwrap_or_else(|_| answer.recv().unwrap());
        assert_eq!(found.as_deref(), Some("shop.weft.test"), "the name the change adds");
    });
    let unknown = state.match_route("elsewhere.weft.test", false);
    assert!(unknown.is_err(), "a name the newest table lacks is still unknown");
}

/// A peer a change to routes.json adds is let in over the channel while another caller reads the change. The table
/// before it lists no peer, so the router taking the channel had no config to take it with and closed the connection
/// in the handshake, and a spread's request sent on to its home was answered "not ready" by the spread
/// (spreads.feature, in a features run under load).
#[test]
fn lets_in_over_the_channel_a_peer_a_change_another_is_reading_adds() {
    use crate::crossing::tests::{THERE, key, router_at};

    let dir = weft_testkit::TempDir::new("router-state");
    let routes = dir.path().join("routes.json");
    std::fs::write(&routes, r#"{"routes": []}"#).unwrap();
    let (own, _) = key(&dir);
    let state = router_at(&dir, 1, Some(&own));
    assert!(crate::crossing::listening(&state).is_none(), "no peer is listed yet");

    let there = weft_testkit::TempDir::new("router-state");
    let (_, peer) = key(&there);
    let table =
        serde_json::json!({"routes": [], "routers": [{"id": "srv_2", "address": THERE, "router_key": peer}]});
    std::fs::write(&routes, table.to_string()).unwrap();
    let reading = state.routes.hold_reading();
    let (sent, answer) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| sent.send(crate::crossing::listening(&state).is_some()).unwrap());
        // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which it must not come yet.
        let early = answer.recv_timeout(Duration::from_millis(200));
        drop(reading);
        let taken = early.unwrap_or_else(|_| answer.recv().unwrap());
        assert!(taken, "the peer the change adds is let in");
    });
}

/// The visitor of a request from `peer`, with the `X-Forwarded-For` it says, or none, as the router notes it.
fn visitor(state: &RouterState, peer: &str, says: Option<&str>) -> String {
    let peer = std::net::SocketAddr::new(peer.parse().unwrap(), 50_000);
    let mut request = axum::extract::Request::new(axum::body::Body::empty());
    request.extensions_mut().insert(axum::extract::ConnectInfo(peer));
    if let Some(says) = says {
        request.headers_mut().insert("x-forwarded-for", says.parse().unwrap());
    }
    let trusted = state.trusted(&request);
    crate::firewall::note_visitor(&mut request, &trusted);
    request.extensions().get::<crate::firewall::Visitor>().unwrap().0.to_string()
}

/// A forwarder with no key is believed by its address: by the table before the change that adds it, its visitors were
/// all taken for that server, by the project's firewall, its rate limit and its log.
#[test]
fn believes_who_a_forwarder_a_change_another_is_reading_adds_says_its_visitor_is() {
    let dir = weft_testkit::TempDir::new("router-state");
    let state = RouterState::new(dir.path());
    let routes = dir.path().join("routes.json");
    let (forwarder, stranger, says) = ("203.0.113.30", "203.0.113.31", Some("198.51.100.7"));
    std::fs::write(&routes, r#"{"routes": []}"#).unwrap();
    assert_eq!(visitor(&state, forwarder, says), forwarder, "not listed yet");

    std::fs::write(&routes, r#"{"routes": [], "forwarders": ["203.0.113.30"]}"#).unwrap();
    let plain = while_another_reads(&state, || visitor(&state, stranger, None));
    assert_eq!(plain.as_deref(), Some(stranger), "a request without one waits for no change");
    let named = once_another_has_read(&state, || visitor(&state, forwarder, says));
    assert_eq!(named, "198.51.100.7");
    let unlisted = while_another_reads(&state, || visitor(&state, stranger, says));
    assert_eq!(unlisted.as_deref(), Some(stranger), "who no table lists, with no wait once it is read");
}

/// Has the routing table in `dir` name `keys` as a control plane changing its secret key does (decision 0176): the
/// first the one it signs with, in `key` and sign-in's, and every one in `keys`; one key alone is named as a
/// settled control plane names it, with no `keys`.
pub(crate) fn naming_keys(dir: &std::path::Path, keys: &[String]) {
    let path = dir.join("routes.json");
    let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let table = table.as_object_mut().unwrap();
    table.insert("key".to_owned(), serde_json::json!(keys[0]));
    if let Some(sign_in) = table.get_mut("sign_in").and_then(serde_json::Value::as_object_mut) {
        sign_in.insert("key".to_owned(), serde_json::json!(keys[0]));
    }
    table.remove("keys");
    if keys.len() > 1 {
        table.insert("keys".to_owned(), serde_json::json!(keys));
    }
    std::fs::write(path, serde_json::Value::Object(table.clone()).to_string()).unwrap();
}

#[test]
fn checks_under_every_key_a_changing_control_plane_names_and_its_one_key_otherwise() {
    use weft_ports::Signer;
    let (old, new) =
        (weft_adapter_crypto::Ed25519Signer::ephemeral(), weft_adapter_crypto::Ed25519Signer::ephemeral());
    let dir = weft_testkit::TempDir::new("router-state");
    std::fs::write(dir.path().join("routes.json"), r#"{"routes": []}"#).unwrap();
    let state = RouterState::new(dir.path());
    let (by_old, by_new) = (old.sign(b"grant"), new.sign(b"grant"));
    assert!(!state.signed(b"grant", &by_old), "a table that names no key believes no grant");

    naming_keys(dir.path(), &[new.public_key(), old.public_key()]);
    assert_eq!(state.table(Loaded::signing_keys), [new.public_key(), old.public_key()]);
    assert!(state.signed(b"grant", &by_old) && state.signed(b"grant", &by_new));
    assert!(!state.signed(b"another grant", &by_old), "a signature over something else");

    naming_keys(dir.path(), &[new.public_key()]);
    assert_eq!(state.table(Loaded::signing_keys), [new.public_key()]);
    assert!(state.signed(b"grant", &by_new));
    assert!(!state.signed(b"grant", &by_old), "the old key, once the change is over");

    // A grant for a project's whole log or full metrics, by a key a change another caller is reading adds.
    naming_keys(dir.path(), &[new.public_key(), old.public_key()]);
    assert!(once_another_has_read(&state, || state.signed(b"grant", &by_old)));
    assert_eq!(while_another_reads(&state, || state.signed(b"another", &by_old)), Some(false), "no wait");
}
