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
    let cname =
        json!({"type": "CNAME", "name": "www", "zone": "shop.example", "value": "shop-1757ems0.weft.test"});
    assert_eq!(added["records"], json!([cname]));
}

#[tokio::test]
async fn says_where_each_domain_stands_once_domains_are_checked_and_nothing_of_it_before() {
    use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
    use weft_domain::Resolved;
    let unchecked = router(state());
    authed(&unchecked, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"})))
        .await;
    let (_, added) = authed(
        &unchecked,
        Method::POST,
        "/v1/projects/shop/domains",
        Some(json!({"domain": "www.shop.com"})),
    )
    .await;
    assert_eq!(added.get("status"), None, "{added}");

    let resolver = MemoryResolver::default();
    resolver.answer(
        "www.shop.com",
        Resolved { aliases: vec!["shop-1757ems0.weft.test".to_owned()], addresses: Vec::new() },
    );
    let checking = crate::domain_checks::DomainChecking::new(resolver, MemoryCertificates::default(), false);
    let app = router(state().with_domain_checks(checking));
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let (_, added) =
        authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": "www.shop.com"})))
            .await;
    assert_eq!(added["status"], "certificate", "{added}");
    assert_eq!(added["status_detail"], "production runs on no server yet");
    authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": "shop.com"}))).await;
    let (_, listed) = authed(&app, Method::GET, "/v1/projects/shop/domains", None).await;
    let said: Vec<_> =
        listed["domains"].as_array().unwrap().iter().map(|d| (&d["domain"], &d["status"])).collect();
    assert_eq!(
        said,
        [(&json!("shop.com"), &json!("waiting")), (&json!("www.shop.com"), &json!("certificate"))]
    );
}

#[tokio::test]
async fn domain_status_detail_names_a_routers_dns_mismatch_or_acme_refusal() {
    use weft_application::ServerKeys;
    use weft_domain::{ServerId, TeamId};

    use super::tests::{TOKEN, call};

    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": "api.example.com"}))).await;
    let keys = ServerKeys { auth: state.server_keys.as_ref() };
    let key = keys.issue(&TeamId::parse("team_default").unwrap(), &ServerId::parse("srv_1").unwrap());
    call(
        &app,
        Method::POST,
        "/v1/agent/claim",
        Some(json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048})),
        Some(&key),
    )
    .await;
    let detail = "api.example.com: waiting for DNS to point here before asking the authority \
                  (resolves to 198.51.100.10; expected 203.0.113.50); trying again in 20 seconds";
    let report = json!({
        "server": "srv_1",
        "apps": [],
        "tls": [{
            "host": "api.example.com",
            "state": "waiting_dns",
            "detail": detail,
            "observed": ["198.51.100.10"],
            "expected": ["203.0.113.50"]
        }]
    });
    assert_eq!(call(&app, Method::POST, "/v1/agent/apps", Some(report), Some(&key)).await.0, StatusCode::OK);

    let (_, listed) = call(&app, Method::GET, "/v1/projects/shop/domains", None, Some(TOKEN)).await;
    let domain = listed["domains"].as_array().unwrap().iter().find(|d| d["domain"] == "api.example.com");
    let domain = domain.expect("domain listed");
    assert!(domain["status_detail"].as_str().unwrap().contains("198.51.100.10"), "{listed}");
}
