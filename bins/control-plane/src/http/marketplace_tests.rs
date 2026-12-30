//! What linking a marketplace service, unlinking and deleting it answer, what each deploys again, and what the audit
//! trail says of it.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::marketplace::password_context;
use weft_domain::marketplace::{MarketplaceName, MarketplaceService, ServiceStatus, TemplateId};
use weft_domain::{ServiceId, TeamId, Timestamp};
use weft_ports::{ActivityStore, MarketplaceStore};

use super::router;
use super::tests::{State, authed, state};

/// Keeps a running service, its password sealed as provisioning seals it: no template is Available, so nothing a
/// client can send makes one yet.
pub(super) async fn keep_service(state: &State, name: &str) {
    let id = ServiceId::parse(&format!("svc_{}", name.replace('-', "_"))).unwrap();
    let service = MarketplaceService {
        team: TeamId::first(),
        name: MarketplaceName::parse(name).unwrap(),
        template: TemplateId::parse("neon").unwrap(),
        status: ServiceStatus::Running,
        server: None,
        image: None,
        memory_mb: None,
        port: Some(5432),
        work: None,
        sealed_password: state.sealer.seal("pw", &password_context(&id)),
        links: Default::default(),
        created_at: Timestamp::from_millis(1),
        detail: None,
        id,
    };
    state.marketplace.create(service).await.unwrap();
}

/// `shop`, its production built from `main` and a preview of `cart`, and the services `shop-db` and `other-db`.
async fn shop() -> (State, Router) {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    for branch in ["main", "cart"] {
        let body = Some(json!({"branch": branch, "commit": "c".repeat(40)}));
        let (_, started) = authed(&app, Method::POST, "/v1/projects/shop/deployments", body).await;
        let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let ready = weft_domain::BuildEnd::Ready;
        state.deployments().finish(&project.id, &id, ready, Vec::new(), None, None).await.unwrap();
    }
    for name in ["shop-db", "other-db"] {
        keep_service(&state, name).await;
    }
    (state, app)
}

const LINK: &str = "/v1/marketplace/services/shop-db/links/shop";

/// The branches an answer says were deployed again, each to its environment.
fn again(answer: &Value) -> Vec<(&str, &str)> {
    let redeploys = answer["redeploys"].as_array().into_iter().flatten();
    redeploys.map(|one| (one["environment"].as_str().unwrap(), one["branch"].as_str().unwrap())).collect()
}

/// A variable a build does not have changes nothing for who visits the app, so each of these deploys again what it
/// changed the variables of, as setting one by hand does (decision 0109).
#[tokio::test]
async fn a_link_an_unlink_and_a_delete_deploy_again_what_they_changed() {
    let (_, app) = shop().await;
    let (status, linked) = authed(&app, Method::PUT, LINK, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{linked}");
    assert_eq!((&linked["project"], &linked["environments"]), (&json!("shop"), &json!(["production"])));
    assert_eq!(again(&linked), [("production", "main")]);

    let (_, linked) = authed(&app, Method::PUT, LINK, Some(json!({"environment": "both"}))).await;
    assert_eq!(linked["environments"], json!(["preview"]), "production has it already: {linked}");
    assert_eq!(again(&linked), [("preview", "cart")]);

    let path = format!("{LINK}?environment=preview&no_redeploy=true");
    let (_, unlinked) = authed(&app, Method::DELETE, &path, None).await;
    assert_eq!(unlinked["environments"], json!(["preview"]));
    assert_eq!(again(&unlinked), [], "asked not to: {unlinked}");

    let (_, deleted) =
        authed(&app, Method::DELETE, "/v1/marketplace/services/shop-db?without_backup=true", None).await;
    assert_eq!(deleted["projects"], json!([{"project": "shop", "environments": ["production"]}]));
    assert_eq!(again(&deleted), [("production", "main")]);
    let (_, vars) = authed(&app, Method::GET, "/v1/projects/shop/env", None).await;
    assert_eq!(vars["variables"], json!([]));
}

/// Its services have no bucket for their backups.
#[tokio::test]
async fn a_delete_without_a_backup_is_refused_until_somebody_says_so_and_then_says_what_is_lost() {
    let (_, app) = shop().await;
    authed(&app, Method::PUT, LINK, Some(json!({}))).await;
    let ask = async |query: &str| {
        authed(&app, Method::DELETE, &format!("/v1/marketplace/services/shop-db{query}"), None).await
    };
    let lost = "It has no complete backup, so all it holds is lost.";
    for query in ["", "?dry_run=true", "?without_backup=false"] {
        let (status, refused) = ask(query).await;
        assert_eq!((status, &refused["code"]), (StatusCode::CONFLICT, &json!("conflict")), "{refused}");
        let said = refused["message"].as_str().unwrap();
        assert!(said.contains("`weft marketplace delete shop-db --without-backup`"), "{said}");
        assert!(said.ends_with(lost), "{said}");
    }
    for dry_run in [true, false] {
        let (status, vars) = authed(&app, Method::GET, "/v1/projects/shop/env", None).await;
        assert_eq!((status, vars["variables"].as_array().unwrap().len()), (StatusCode::OK, 1), "{vars}");
        let (status, gone) = ask(&format!("?without_backup=true&dry_run={dry_run}")).await;
        assert_eq!((status, &gone["loses"]), (StatusCode::OK, &json!(lost)), "{gone}");
    }
    let (_, gone) = ask("?without_backup=true").await;
    assert_eq!(gone, json!({"service": "shop-db", "deleted": false}));
}

/// A URL the team set reaches a database nothing else may know of: it is not written over, and the answer says how to
/// have the link instead.
#[tokio::test]
async fn refuses_a_link_that_would_take_a_variables_place() {
    let (_, app) = shop().await;
    let own = json!({"value": "postgres://theirs", "environments": "production"});
    authed(&app, Method::PUT, "/v1/projects/shop/env/DATABASE_URL", Some(own)).await;
    let (status, refused) = authed(&app, Method::PUT, LINK, Some(json!({}))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")), "{refused}");
    assert!(refused["message"].as_str().unwrap().contains("weft env unset shop DATABASE_URL"), "{refused}");
    let (_, values) = authed(&app, Method::GET, "/v1/projects/shop/env/values/production", None).await;
    assert_eq!(values["values"], json!({"DATABASE_URL": "postgres://theirs"}));
    // As it says to, and then it links.
    authed(&app, Method::DELETE, "/v1/projects/shop/env/DATABASE_URL", None).await;
    let (status, linked) = authed(&app, Method::PUT, LINK, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{linked}");
}

/// The log named the service a project was linked to, and not the project whose production variable changed.
#[tokio::test]
async fn the_audit_trail_names_the_project_and_writes_a_dry_run_down_as_not_done() {
    let (state, app) = shop().await;
    let (_, would) = authed(&app, Method::PUT, LINK, Some(json!({"dry_run": true}))).await;
    assert_eq!((&would["dry_run"], again(&would)), (&json!(true), vec![("production", "main")]));
    authed(&app, Method::PUT, LINK, Some(json!({}))).await;
    let trail = state.activity.recent(&TeamId::first(), 2).await.unwrap();
    let said: Vec<_> = trail.iter().map(|entry| (entry.what.as_str(), entry.done)).collect();
    let link = "marketplace.link /v1/marketplace/services/shop-db/links/shop";
    assert_eq!(said, [(link, true), (&format!("{link} (dry run, not done)"), false)]);
}
