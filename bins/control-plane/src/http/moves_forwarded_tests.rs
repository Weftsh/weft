//! The domains a server still forwards once an app has moved off it (decision 0071): who believes whom, what the servers
//! list says of them, and what removing the server says.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::super::tests::authed;
use super::plane;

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
