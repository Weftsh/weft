//! A project's production is shown, and checked, at its verified custom domain: on the projects list, the project,
//! its deployments, and uptime.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_adapter_fakes::{MemoryCertificates, MemoryResolver};
use weft_domain::{Resolved, TeamId};

use super::router;
use super::tests::{authed, state};

/// `shop` in production, with `www.shop.example` verified (live over HTTP: a name no public authority issues
/// certificates for, pointing at production), `later.shop.com` added but not pointing anywhere yet, and `blog`
/// with no domain.
async fn plane() -> (crate::state::AppState<crate::state::InMemory>, axum::Router, Arc<MemoryResolver>) {
    let resolver = Arc::new(MemoryResolver::default());
    let checking = crate::domain_checks::DomainChecking::new(
        Arc::clone(&resolver),
        MemoryCertificates::default(),
        false,
    );
    let state = state().with_domain_checks(checking);
    let app = router(state.clone());
    for name in ["shop", "blog"] {
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": name, "repo": "acme/shop"}))).await;
        let (_, started) =
            authed(&app, Method::POST, &format!("/v1/projects/{name}/deployments"), None).await;
        let project = state.projects().get(&TeamId::first(), name).await.unwrap();
        let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        state
            .deployments()
            .finish(&project.id, &id, weft_domain::BuildEnd::Ready, Vec::new(), None, None)
            .await
            .unwrap();
    }
    // Set before the domain is added: adding one checks it fresh, and a check is kept for twenty seconds.
    resolver.answer(
        "www.shop.example",
        Resolved { aliases: vec!["shop-1757ems0.weft.test".to_owned()], addresses: Vec::new() },
    );
    for domain in ["www.shop.example", "later.shop.com"] {
        let (status, added) =
            authed(&app, Method::POST, "/v1/projects/shop/domains", Some(json!({ "domain": domain }))).await;
        assert_eq!(status, StatusCode::CREATED, "{added}");
    }
    (state, app, resolver)
}

#[tokio::test]
async fn projects_show_their_verified_custom_domain_and_the_platform_name_only_without_one() {
    let (_, app, _) = plane().await;
    let (_, listed) = authed(&app, Method::GET, "/v1/projects", None).await;
    let urls: Vec<_> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["name"].as_str().unwrap().to_owned(), p["url"].clone(), p["production"]["url"].clone()))
        .collect();
    assert!(
        urls.contains(&(
            "shop".to_owned(),
            json!("https://www.shop.example"),
            json!("https://www.shop.example")
        )),
        "{listed}"
    );
    let blog = urls.iter().find(|(name, _, _)| name == "blog").unwrap_or_else(|| panic!("{listed}"));
    let blog_url = blog.1.as_str().unwrap();
    assert!(blog_url.starts_with("https://blog-") && blog_url.ends_with(".weft.test"), "{listed}");
    assert_eq!(blog.1, blog.2, "{listed}");

    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shop["url"], "https://www.shop.example", "{shop}");
    assert_eq!(shop["production"]["url"], "https://www.shop.example", "{shop}");

    let (_, deployments) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(deployments[0]["production"], true, "{deployments}");
    assert_eq!(deployments[0]["url"], "https://www.shop.example", "{deployments}");
}

#[tokio::test]
async fn a_project_whose_domains_are_none_verified_keeps_its_platform_name() {
    let (_, app, _) = plane().await;
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "later", "repo": "acme/later"}))).await;
    let (status, _) =
        authed(&app, Method::POST, "/v1/projects/later/domains", Some(json!({"domain": "later.example"})))
            .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, later) = authed(&app, Method::GET, "/v1/projects/later", None).await;
    let url = later["url"].as_str().unwrap();
    assert!(url.starts_with("https://later-") && url.ends_with(".weft.test"), "{later}");
}

#[tokio::test]
async fn a_preview_keeps_its_preview_address_while_production_shows_the_custom_domain() {
    let (_, app, _) = plane().await;
    let (status, started) =
        authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(json!({"branch": "feature/login"})))
            .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let preview = started["url"].as_str().unwrap();
    assert!(preview.contains("feature-login--shop-") && preview.ends_with(".preview.test"), "{started}");
    let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    assert_eq!(started["url"], "https://www.shop.example", "{started}");
    let (_, deployments) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    for d in deployments.as_array().unwrap() {
        if d["production"] == true {
            assert_eq!(d["url"], "https://www.shop.example", "{d}");
        } else {
            assert_ne!(d["url"], "https://www.shop.example", "{d}");
        }
    }
}
#[tokio::test]
async fn a_private_project_keeps_the_address_its_networks_reach_it_at() {
    let (_, app, _) = plane().await;
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "inner", "repo": "acme/inner"}))).await;
    let (status, made) =
        authed(&app, Method::PUT, "/v1/projects/inner/access/private", Some(json!({"private": "on"}))).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let (_, inner) = authed(&app, Method::GET, "/v1/projects/inner", None).await;
    assert_eq!(inner["url"], "http://inner.internal", "{inner}");
}

#[tokio::test]
async fn uptime_reads_production_at_its_verified_custom_domain() {
    let (_, app, _) = plane().await;
    let (_, shop) = authed(&app, Method::GET, "/v1/projects/shop/uptime", None).await;
    assert_eq!(shop["url"], "https://www.shop.example/", "{shop}");
    let (_, blog) = authed(&app, Method::GET, "/v1/projects/blog/uptime", None).await;
    let url = blog["url"].as_str().unwrap();
    assert!(url.starts_with("https://blog-") && url.ends_with(".weft.test/"), "{blog}");
}
