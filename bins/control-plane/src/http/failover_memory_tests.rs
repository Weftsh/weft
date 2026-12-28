//! What is set aside for an app whose server fails while a deploy with more memory is under way there (decision 0257):
//! what it was started again with, until its new server is handed that deploy and looks for room.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{CannedProbe, ManualClock};

use super::*;

/// The work srv_c is handed when it asks with `memory_mb` of its own.
async fn srv_c_asks(shop: &Shop, memory_mb: u64) -> Value {
    let hello = json!({"server": "srv_c", "memory_mb": memory_mb, "address": "203.0.113.99",
                       "takes_memory": true, "folder": "fld_1"});
    let (status, claimed) = agent(&shop.app, "/v1/agent/claim", hello).await;
    assert_eq!(status, StatusCode::OK, "{claimed}");
    claimed["job"].clone()
}

/// Where production is, and what is set aside for it there.
async fn aside(shop: &Shop) -> (ServerId, u64) {
    let placed = shop.state.servers.placements_of(std::slice::from_ref(&shop.project)).await.unwrap();
    let [production] = placed.as_slice() else { panic!("{placed:?}") };
    (production.server.clone(), production.memory_mb)
}

async fn newest_deploy(shop: &Shop) -> Value {
    authed(&shop.app, Method::GET, "/v1/projects/shop/deployments", None).await.1[0].clone()
}

#[tokio::test]
async fn a_deploy_its_failed_server_reports_late_raises_nothing_where_the_app_started_again() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let shop = Shop::in_state(state).await;
    shop.sets_aside(Production, ("srv_a", 512)).await;
    shop.built("srv_a", "main").await;
    shop.says(Production, 2048).await;
    let deploy = shop.deploys("main").await;
    let job = shop.claims("srv_a", None).await;
    assert_eq!((&job["work"]["revision"], &job["work"]["memory_mb"]), (&json!(deploy), &json!(2048)));
    assert_eq!(aside(&shop).await, (id("srv_a"), 2048));

    // srv_a falls silent as it builds, and only srv_c still calls in: it has too little for 2048.
    clock.advance(Duration::from_secs(31));
    assert_eq!(srv_c_asks(&shop, 1024).await, Value::Null);
    let started = Timestamp::from_millis(0);
    let probe = CannedProbe::default();
    crate::failover::fail_over_every_failed_server(&shop.state, &probe, started).await.unwrap();
    let kept = (id("srv_c"), 512);
    assert_eq!(aside(&shop).await, kept, "it started again with less");

    // srv_a comes back and reports the deploy ready, past its lease.
    let report = format!("/v1/agent/jobs/{}/report", job["id"].as_str().unwrap());
    let done = json!({"server": "srv_a", "succeeded": true, "commit": "c".repeat(40)});
    let (status, refused) = agent(&shop.app, &report, done).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(shop.claims("srv_a", None).await, Value::Null, "the app is srv_c's");
    let newest = newest_deploy(&shop).await;
    assert_eq!((&newest["id"], &newest["production"]), (&json!(deploy), &json!(false)), "{newest}");
    for passes in 0..2 {
        assert_eq!(aside(&shop).await, kept, "after {passes} passes");
        assert_eq!(shop.told("srv_c").await, all(&production(Some(512))), "after {passes} passes");
        // Its deploy waits for more than it has, which is a reason to look, and there is nothing to do.
        let looked = vec![(TeamId::first(), Ok(false))];
        assert_eq!(crate::moving::step_every_team(&shop.state).await, looked, "after {passes} passes");
    }

    // srv_c looks for room for that deploy before it is handed it.
    assert_eq!(srv_c_asks(&shop, 1024).await, Value::Null);
    let newest = newest_deploy(&shop).await.to_string();
    let why = "shop needs 2048 MB, which srv_c has no room for, and it has a custom domain that reaches it by srv_c";
    assert!(newest.contains(why), "{newest}");
    assert_eq!(aside(&shop).await, kept);
    let job = srv_c_asks(&shop, 4096).await;
    assert_eq!((&job["work"]["revision"], &job["work"]["memory_mb"]), (&json!(deploy), &json!(2048)));
    assert_eq!(aside(&shop).await, (id("srv_c"), 2048));
    assert_eq!(shop.told("srv_c").await, all(&production(Some(2048))), "raised before it is built");
    shop.ends("srv_c", &job).await;
    assert_eq!(newest_deploy(&shop).await["production"], json!(true));
}
