//! What a server that production left still forwards, where the names are the owner's to change (decision 0071), and
//! what is said of it.

use super::*;

/// shop.example.com reaches shop by srv_1's address (this control plane publishes no names): once shop's move is over,
/// srv_1 still forwards that domain to srv_2, which still believes who asked from srv_1, and nothing else of shop.
#[tokio::test]
async fn the_server_production_left_forwards_a_domain_on_its_address_after_the_move() {
    let plane = plane().await;
    let id = plane.moved_off_srv_1().await;
    let forwarding = json!({"part": "forwarding", "id": id.as_str(), "to": "203.0.113.2"});
    assert_eq!(plane.part("srv_1", "shop.example.com").await, Some(forwarding));
    assert!(!plane.routed("srv_1", "shop-1757ems0.weft.test").await, "Weft's own names point at srv_2 now");
    assert_eq!(plane.part("srv_2", "shop.example.com").await, None, "srv_2 runs it as its own");
    assert_eq!(plane.forwarders("srv_2").await, json!(["203.0.113.1"]));

    authed(&plane.app, Method::DELETE, "/v1/projects/shop/domains/shop.example.com", None).await;
    assert!(!plane.routed("srv_1", "shop.example.com").await, "nothing left to forward");
    assert_eq!(plane.forwarders("srv_2").await, json!([]));
}

/// Removing the server production left ends its forwarding, and says which record to change: the domain still
/// pointed there.
#[tokio::test]
async fn removing_the_server_says_the_domain_it_forwarded_still_points_there() {
    let plane = plane().await;
    plane.moved_off_srv_1().await;
    let (status, removed) = authed(&plane.app, Method::POST, "/v1/servers/srv_1/remove", None).await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let record = json!({"type": "A", "name": "shop", "zone": "example.com", "value": "203.0.113.2"});
    assert_eq!(removed["repoint"][0]["domain"], "shop.example.com");
    assert_eq!(removed["repoint"][0]["records"], json!([record]));
    assert_eq!(plane.forwarders("srv_2").await, json!([]), "srv_1 forwards nothing now");
}

/// `weft servers list` names the move on both servers, holds the app's room on the one it moves to from the booking,
/// and, once it is over, says which domain the server it left still forwards and the record that ends it.
#[tokio::test]
async fn the_servers_list_names_each_move_on_both_servers_and_what_the_one_left_still_forwards() {
    let plane = plane().await;
    let shop = plane.listed("srv_1").await["reserved_mb"].clone();
    assert_eq!(plane.listed("srv_2").await["reserved_mb"], 0);
    let id = plane.drain().await;
    let moving =
        json!([{"id": id.as_str(), "app": "shop", "from": "srv_1", "to": "srv_2", "phase": "booked"}]);
    let (srv_1, srv_2) = (plane.listed("srv_1").await, plane.listed("srv_2").await);
    assert_eq!((&srv_1["moving"], &srv_2["moving"]), (&moving, &moving));
    assert_eq!(srv_2["reserved_mb"], shop, "the booking holds shop's room on srv_2");
    assert_eq!(srv_2["apps"], Value::Null, "placed there only at the switch");
    assert_eq!(srv_1["forwards"], Value::Null, "its window is the move's own");

    plane.finish(&id).await;
    let (srv_1, srv_2) = (plane.listed("srv_1").await, plane.listed("srv_2").await);
    assert_eq!((&srv_1["moving"], &srv_2["moving"]), (&Value::Null, &Value::Null));
    assert_eq!((&srv_2["reserved_mb"], &srv_2["apps"]), (&shop, &json!(["shop"])));
    let record = json!({"type": "A", "name": "shop", "zone": "example.com", "value": "203.0.113.2"});
    assert_eq!(srv_1["forwards"][0]["domain"], "shop.example.com");
    assert_eq!(srv_1["forwards"][0]["records"], json!([record]));
    assert_eq!(srv_2["forwards"], Value::Null);
}

/// srv_1 forwards shop's visitors to srv_2, which believes who they are. srv_3, taken over, calls in after srv_1 and
/// says it is where srv_1 is: srv_2 was then told srv_3's key for that address, refused srv_1 and took srv_3's word.
#[tokio::test]
async fn a_server_that_says_it_is_where_another_is_changes_nothing_of_who_a_third_believes() {
    let plane = plane().await;
    let id = plane.drain().await;
    for (server, reached) in [("srv_2", "staged"), ("srv_1", "stopped")] {
        plane.says(server, &id, reached).await;
    }
    let key = |half: &str| format!("ed25519:{}", half.repeat(32));
    let calls_in = async |server: &str, address: &str, key: String| {
        plane.clock.advance(Duration::from_secs(1));
        let hello = json!({"server": server, "address": address, "router_key": key});
        agent(&plane.app, "/v1/agent/claim", hello).await;
    };
    let told = async || {
        let path = "/v1/agent/routes?server=srv_2";
        let (_, table) = call(&plane.app, Method::GET, path, None, Some(AGENT_TOKEN)).await;
        ["routers", "forwarders", "forwarding"].map(|part| table[part].clone())
    };
    calls_in("srv_3", "203.0.113.9", key("c3")).await;
    calls_in("srv_1", "203.0.113.1", key("a1")).await;
    let before = told().await;
    let srv_1 = json!([{"id": "srv_1", "address": "203.0.113.1", "router_key": key("a1")}]);
    assert_eq!((&before[0], &before[1]), (&srv_1, &json!(["203.0.113.1"])));
    for (address, half) in [("203.0.113.1", "c3"), ("::ffff:203.0.113.1", "c3"), ("203.0.113.9", "a1")] {
        calls_in("srv_3", address, key(half)).await;
        assert_eq!(told().await, before, "{address} with {half}");
    }
    assert_eq!(before[2], srv_1, "who forwards to it, by its id and key");
}

/// Where `server` is, and the key its router proves itself with.
fn router_of(server: &str) -> (&'static str, String) {
    let (address, half) = if server == "srv_1" { ("203.0.113.1", "a1") } else { ("203.0.113.2", "b2") };
    (address, format!("ed25519:{}", half.repeat(32)))
}

impl Plane {
    /// `server` calls in as an agent whose router has a key does, saying `moves` of its moves.
    async fn calls_in(&self, server: &str, moves: Value) {
        let (address, router_key) = router_of(server);
        let hello = json!({"server": server, "address": address, "router_key": router_key, "moves": moves});
        let (status, claimed) = agent(&self.app, "/v1/agent/claim", hello).await;
        assert_eq!(status, StatusCode::OK, "{claimed}");
    }

    /// Whether srv_2's router takes the channel from srv_1's and believes who it says asked.
    async fn srv_2_takes_what_srv_1_sends_on(&self) -> bool {
        let path = "/v1/agent/routes?server=srv_2";
        let (_, table) = call(&self.app, Method::GET, path, None, Some(AGENT_TOKEN)).await;
        let (address, router_key) = router_of("srv_1");
        let srv_1 = json!([{"id": "srv_1", "address": address, "router_key": router_key}]);
        let told = ["routers", "forwarders", "forwarding"].map(|part| table[part].clone());
        let listed = told == [srv_1.clone(), json!([address]), srv_1];
        assert!(listed || told.iter().all(|part| part.is_null() || part == &json!([])), "{told:?}");
        listed
    }
}

/// srv_1 may read the switch before srv_2 does. srv_2 then goes by its table from before it, and refused a router that
/// table did not list, so the visitor got a 502 (`specs/tla/MovedCertificatesMC.must-fail-unlisted.cfg`). The team has
/// no edge.
#[tokio::test]
async fn the_server_an_app_moves_to_takes_what_the_old_one_sends_on_from_the_booking_until_the_move_is_over()
{
    for cancelled in [false, true] {
        let plane = plane().await;
        // Its visitors would be sent on by srv_1 after the move too.
        authed(&plane.app, Method::DELETE, "/v1/projects/shop/domains/shop.example.com", None).await;
        for server in ["srv_1", "srv_2"] {
            plane.calls_in(server, json!([])).await;
        }
        assert!(!plane.srv_2_takes_what_srv_1_sends_on().await, "nothing moves");
        let id = plane.drain().await;
        assert!(plane.srv_2_takes_what_srv_1_sends_on().await, "booked");
        let steps = [("srv_2", "staged"), ("srv_1", "stopped"), ("srv_2", "running")];
        for (server, reached) in &steps[..if cancelled { 1 } else { 3 }] {
            plane.calls_in(server, json!([{"id": id.as_str(), "reached": reached}])).await;
            assert!(plane.srv_2_takes_what_srv_1_sends_on().await, "{reached}");
        }
        crate::moving::step_every_team(&plane.state).await;
        // Past the time a move has to switch, and past the ten minutes the old server sends visitors on.
        plane.clock.advance(Duration::from_secs(46 * 60));
        for server in ["srv_1", "srv_2"] {
            plane.calls_in(server, json!([])).await;
        }
        for _ in 0..2 {
            crate::moving::step_every_team(&plane.state).await;
        }
        let over = if cancelled { MovePhase::Cancelled } else { MovePhase::Done };
        assert_eq!(plane.phase(&id).await, over);
        assert!(!plane.srv_2_takes_what_srv_1_sends_on().await, "{over:?}");
    }
}
