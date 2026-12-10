//! `RouterState`'s choice of a replica as upstreams.json changes under it.

use std::sync::mpsc;
use std::time::Duration;

use weft_contracts::{HostRoute, RouteEnvironment, Upstreams};

use super::RouterState;

fn route() -> HostRoute {
    HostRoute {
        host: "shop.weft.test".into(),
        project: "shop".into(),
        revision: "rev_1".into(),
        environment: RouteEnvironment::Production,
        freeze_after_seconds: Some(60),
        moving: None,
    }
}

/// A frozen app's held requests are all let go at once when it wakes (decision 0017). One of them reads the
/// upstreams.json that names its new replica; the others, which looked while it read, were handed the contents
/// before: no replica, which answered "This app is starting", or, where the router had not read upstreams.json
/// since the app froze, the replica stopped as it froze, which refused the connection (a 502). Both were found by
/// the load suite's wake storms (decision 0118).
#[test]
fn a_request_let_go_as_the_app_wakes_finds_the_replica_another_is_reading() {
    for before in ["", r#""127.0.0.1:41000""#] {
        let dir = weft_testkit::TempDir::new("router-state");
        let state = RouterState::new(dir.path());
        let route = route();
        let key = Upstreams::key(&route.project, &route.revision);
        let upstreams = dir.path().join("upstreams.json");
        let write = |replicas: &str, generation: u64| {
            let json = format!(r#"{{"upstreams": {{"{key}": [{replicas}]}}, "generation": {generation}}}"#);
            std::fs::write(&upstreams, json).unwrap();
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
    assert!(state.match_route("shop.weft.test", false).is_none(), "nothing is deployed yet");

    std::fs::write(&routes, serde_json::json!({ "routes": [route()] }).to_string()).unwrap();
    let reading = state.routes.hold_reading();
    let (sent, answer) = mpsc::channel();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let found = state.match_route("shop.weft.test", false).map(|(route, ..)| route.host);
            sent.send(found).unwrap();
        });
        let early = answer.recv_timeout(Duration::from_millis(200));
        drop(reading);
        let found = early.unwrap_or_else(|_| answer.recv().unwrap());
        assert_eq!(found.as_deref(), Some("shop.weft.test"), "the name the change adds");
    });
    let unknown = state.match_route("elsewhere.weft.test", false);
    assert!(unknown.is_none(), "a name the newest table lacks is still unknown");
}
