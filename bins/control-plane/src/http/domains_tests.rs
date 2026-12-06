use std::time::Duration;

use axum::http::{Method, StatusCode};
use serde_json::json;

use super::router;
use super::tests::{authed, state};

#[tokio::test]
async fn a_domain_added_once_names_are_published_is_pointed_at_productions_name_before_the_first_pass() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    // From the moment the names loop is made, production's name follows production, whether or not the loop has
    // had its first turn: under load it may not have.
    let _publishing =
        crate::names::run(state.clone(), weft_adapter_fakes::MemoryDns::default(), false, Duration::ZERO);
    let (status, added) =
        authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": "www.shop.example"})))
            .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    let cname = json!({"type": "CNAME", "name": "www", "zone": "shop.example", "value": "shop.weft.test"});
    assert_eq!(added["records"], json!([cname]));
}
