use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::*;

/// What a test says this server has: the apps built, stopped and running here.
#[derive(Default)]
struct Has {
    built: BTreeSet<&'static str>,
    stopped: BTreeSet<&'static str>,
    running: BTreeSet<&'static str>,
    /// The moves whose requests the router holds.
    holding: BTreeSet<&'static str>,
}

impl Here for Has {
    fn built(&self, key: &str) -> bool {
        self.built.contains(key)
    }
    fn stopped(&self, key: &str) -> bool {
        self.stopped.contains(key)
    }
    fn running(&self, key: &str) -> bool {
        self.running.contains(key)
    }
    fn holding(&self, id: &str) -> bool {
        self.holding.contains(id)
    }
}

fn route(host: &str, revision: &str, moving: &Value) -> Value {
    json!({"host": host, "project": "prj_1", "revision": revision, "environment": "production", "moving": moving})
}

fn table(routes: &[Value]) -> RoutingTable {
    serde_json::from_value(json!({ "routes": routes })).unwrap()
}

fn said(table: &RoutingTable, here: &Has) -> Vec<(String, MoveReached)> {
    reports(table, here).into_iter().map(|r| (r.id.into(), r.reached)).collect()
}

#[test]
fn says_a_move_staged_only_once_every_app_of_it_is_built_here() {
    let arriving = json!({"part": "arriving", "id": "mov_1"});
    // Production, its custom domain, and an older build of its branch at the preview name, all production's.
    let table = table(&[
        route("shop.weft.test", "rev_2", &arriving),
        route("shop.example.com", "rev_2", &arriving),
        route("main--shop.preview.test", "rev_1", &arriving),
    ]);
    let mut has = Has { built: BTreeSet::from(["prj_1/rev_2"]), ..Has::default() };
    assert_eq!(said(&table, &has), [], "rev_1 is not built here yet");
    has.built.insert("prj_1/rev_1");
    assert_eq!(said(&table, &has), [("mov_1".to_owned(), MoveReached::Staged)]);
    assert!(acting(&table), "the claim is not held while a move waits on this server");
    assert_eq!(held_back(&table), BTreeSet::from(["prj_1/rev_1".to_owned(), "prj_1/rev_2".to_owned()]));
}

#[test]
fn says_each_part_its_own_step_and_nothing_for_an_app_it_forwards() {
    let table = table(&[
        route("shop.weft.test", "rev_1", &json!({"part": "leaving", "id": "mov_1"})),
        route("blog.weft.test", "rev_7", &json!({"part": "arrived", "id": "mov_2"})),
        route("docs.weft.test", "rev_9", &json!({"part": "forwarding", "id": "mov_3", "to": "203.0.113.2"})),
        route("wiki.weft.test", "rev_4", &Value::Null),
    ]);
    let none = Has::default();
    assert_eq!(said(&table, &none), [], "nothing reached yet");
    let has = Has {
        stopped: BTreeSet::from(["prj_1/rev_1", "prj_1/rev_9"]),
        running: BTreeSet::from(["prj_1/rev_7", "prj_1/rev_9"]),
        ..Has::default()
    };
    assert_eq!(
        said(&table, &has),
        [("mov_1".to_owned(), MoveReached::Stopped), ("mov_2".to_owned(), MoveReached::Running)]
    );
    let back = held_back(&table);
    assert_eq!(
        back,
        BTreeSet::from(["prj_1/rev_1".to_owned(), "prj_1/rev_9".to_owned()]),
        "it runs what arrived"
    );
}

#[test]
fn holds_its_claims_again_once_no_move_waits_on_it() {
    let forwarding = table(&[route(
        "docs.weft.test",
        "rev_9",
        &json!({"part": "forwarding", "id": "mov_3", "to": "203.0.113.2"}),
    )]);
    assert!(!acting(&forwarding), "forwarding is the router's alone");
    let still = table(&[route("wiki.weft.test", "rev_4", &Value::Null)]);
    assert!(!acting(&still) && held_back(&still).is_empty());
}

/// Production and the preview it was promoted from, one revision, with each one's part here.
fn promoted(production: &Value, preview: &Value) -> RoutingTable {
    table(&[route("shop.weft.test", "rev_1", production), route("idea--shop.preview.test", "rev_1", preview)])
}

#[test]
fn a_revision_one_route_still_runs_here_is_not_held_back_by_a_move_of_the_other() {
    let shared = BTreeSet::from(["prj_1/rev_1".to_owned()]);
    let part = |part: &str| json!({"part": part, "id": "mov_1", "to": "203.0.113.2"});
    for moving in ["arriving", "leaving", "forwarding"] {
        assert_eq!(held_back(&promoted(&Value::Null, &part(moving))), BTreeSet::new(), "previews {moving}");
        assert_eq!(held_back(&promoted(&part(moving), &Value::Null)), BTreeSet::new(), "production {moving}");
        assert_eq!(held_back(&promoted(&part(moving), &part("arrived"))), BTreeSet::new(), "arrived first");
        assert_eq!(
            held_back(&promoted(&part(moving), &part("forwarding"))),
            shared,
            "every route of it moving"
        );
    }
}

#[test]
fn says_a_route_let_go_of_once_the_router_holds_its_requests_where_another_keeps_the_revision_running() {
    let leaving = json!({"part": "leaving", "id": "mov_1"});
    let forwarding = json!({"part": "forwarding", "id": "mov_2", "to": "203.0.113.2"});
    let shared = BTreeSet::from(["prj_1/rev_1"]);
    let running = Has { built: shared.clone(), running: shared.clone(), ..Has::default() };
    let held = Has { holding: BTreeSet::from(["mov_1"]), ..running };
    let let_go = [("mov_1".to_owned(), MoveReached::Stopped)];
    for table in [promoted(&Value::Null, &leaving), promoted(&leaving, &Value::Null)] {
        assert_eq!(said(&table, &Has { running: shared.clone(), ..Has::default() }), [], "it may answer yet");
        assert_eq!(said(&table, &held), let_go, "production or its preview runs on");
    }
    // The last to leave takes the process with it: it is stopped first, as any app's.
    let last = promoted(&leaving, &forwarding);
    assert_eq!(said(&last, &held), [], "it runs yet");
    assert_eq!(said(&last, &Has { stopped: shared, ..Has::default() }), let_go);
}
