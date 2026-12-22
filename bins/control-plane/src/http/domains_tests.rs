use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
use weft_domain::Resolved;

use super::router;
use super::tests::{State, agent, authed, state};

/// `shop` with `domain`, its production built and served on srv_1, beside srv_2, which runs nothing of it.
async fn on_srv_1(state: State, domain: &str) -> Router {
    let app = router(state);
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let hello = |server: &str, at: &str| json!({"server": server, "version": "0.3.0", "memory_mb": 2048, "address": at});
    let (_, claimed) = agent(&app, "/v1/agent/claim", hello("srv_1", "95.217.0.1")).await;
    let report = format!("/v1/agent/jobs/{}/report", claimed["job"]["id"].as_str().unwrap());
    agent(&app, &report, json!({"server": "srv_1", "succeeded": true})).await;
    agent(&app, "/v1/agent/claim", hello("srv_2", "95.217.0.2")).await;
    let added =
        authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({"domain": domain}))).await;
    assert_eq!(added.0, StatusCode::CREATED, "{}", added.1);
    app
}

/// `server` says `host` is `state`, for `detail`.
async fn says(app: &Router, server: &str, host: &str, state: &str, detail: &str) {
    let tls = json!([{"host": host, "state": state, "detail": detail, "not_after": u64::MAX}]);
    let report = json!({"server": server, "apps": [], "tls": tls});
    assert_eq!(agent(app, "/v1/agent/apps", report).await.0, StatusCode::OK);
}

/// shop's only domain, as `domains.list` answers.
async fn domain_of(app: &Router) -> Value {
    authed(app, Method::GET, "/v1/projects/shop/domains", None).await.1["domains"][0].clone()
}

/// A control plane that checks where domains stand, whose DNS gives `www.shop.com` `resolved`.
fn checking(resolved: Resolved) -> State {
    let resolver = MemoryResolver::default();
    resolver.answer("www.shop.com", resolved);
    let certificates = MemoryCertificates::default();
    state().with_domain_checks(crate::domain_checks::DomainChecking::new(resolver, certificates, false))
}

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
    let app = on_srv_1(state(), "api.example.com").await;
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
    assert_eq!(agent(&app, "/v1/agent/apps", report).await.0, StatusCode::OK);

    let (_, listed) = authed(&app, Method::GET, "/v1/projects/shop/domains", None).await;
    let domain = listed["domains"].as_array().unwrap().iter().find(|d| d["domain"] == "api.example.com");
    let domain = domain.expect("domain listed");
    assert!(domain["status_detail"].as_str().unwrap().contains("198.51.100.10"), "{listed}");
}

#[tokio::test]
async fn a_domain_pointing_elsewhere_keeps_where_it_points() {
    let vercel = Resolved { aliases: vec!["cname.vercel-dns.com".to_owned()], addresses: Vec::new() };
    let app = on_srv_1(checking(vercel), "www.shop.com").await;
    says(&app, "srv_1", "www.shop.com", "waiting_dns", "waiting for DNS to point here").await;
    let domain = domain_of(&app).await;
    // The dashboard, the CLI and the importer say "It points at" before these words.
    assert_eq!(
        (&domain["status"], &domain["status_detail"]),
        (&json!("elsewhere"), &json!("Vercel (cname.vercel-dns.com)"))
    );
}

#[tokio::test]
async fn a_domain_at_production_says_what_its_router_waits_for() {
    let here = Resolved { aliases: vec!["shop-1757ems0.weft.test".to_owned()], addresses: Vec::new() };
    let app = on_srv_1(checking(here), "www.shop.com").await;
    let before = domain_of(&app).await;
    assert_eq!(before["status"], "certificate", "{before}");
    says(&app, "srv_1", "www.shop.com", "refused", "too many certificates already issued").await;
    let domain = domain_of(&app).await;
    assert_eq!(
        (&domain["status"], &domain["status_detail"]),
        (&json!("certificate"), &json!("too many certificates already issued"))
    );
}

#[tokio::test]
async fn a_server_that_does_not_run_a_project_says_nothing_of_its_domains() {
    let app = on_srv_1(state(), "www.shop.com").await;
    says(&app, "srv_2", "www.shop.com", "refused", "call this number to renew your domain").await;
    assert_eq!(domain_of(&app).await.get("status_detail"), None, "srv_2 runs nothing of shop");
    says(&app, "srv_1", "www.shop.com", "refused", "rateLimited").await;
    assert_eq!(domain_of(&app).await["status_detail"], "rateLimited", "srv_1 serves its production");
    says(&app, "srv_2", "www.shop.com", "active", "").await;
    assert_eq!(domain_of(&app).await["status_detail"], "rateLimited", "nor does srv_2 say that all is well");
}

#[tokio::test]
async fn a_servers_words_reach_nobody_with_control_characters() {
    let app = on_srv_1(state(), "www.shop.com").await;
    says(&app, "srv_1", "www.shop.com", "refused", "\u{1b}[2J\u{1b}]0;owned\u{7}\r\n\u{202e}detimiLetar")
        .await;
    assert_eq!(domain_of(&app).await["status_detail"], " [2J ]0;owned    detimiLetar");
    let (_, diagnosis) = authed(&app, Method::GET, "/v1/servers/srv_1/diagnose", None).await;
    assert_eq!(diagnosis["tls"][0]["detail"], " [2J ]0;owned    detimiLetar", "{diagnosis}");
    says(&app, "srv_1", "\u{1b}[31mwww.shop.com", "refused", "rateLimited").await;
    let (_, diagnosis) = authed(&app, Method::GET, "/v1/servers/srv_1/diagnose", None).await;
    assert_eq!(diagnosis["tls"].as_array().map_or(0, Vec::len), 0, "no host has such a name: {diagnosis}");
}
