//! What linking a marketplace service, unlinking and deleting it answer, what each deploys again, and what the audit
//! trail says of it.

use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use weft_adapter_fakes::ManualClock;
use weft_application::marketplace::{CannotRun, MarketplaceError, ShownService, password_context};
use weft_domain::marketplace::{
    Door, MarketplaceName, MarketplaceService, ServiceStatus, ServiceTemplate, TemplateId, catalog_entry,
    service_host,
};
use weft_domain::{AgentReport, ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::{ActivityStore, MarketplaceStore, ServerStore};

use super::failure::Failure;
use super::marketplace::{catalog_item, view};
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

/// The project `name`, its production built from `main` and a preview of `cart`.
pub(super) async fn built(state: &State, app: &Router, name: &str) {
    let made = json!({"name": name, "repo": format!("acme/{name}")});
    authed(app, Method::POST, "/v1/projects", Some(made)).await;
    let project = state.projects().get(&TeamId::first(), name).await.unwrap();
    for branch in ["main", "cart"] {
        let body = Some(json!({"branch": branch, "commit": "c".repeat(40)}));
        let (_, started) = authed(app, Method::POST, &format!("/v1/projects/{name}/deployments"), body).await;
        let id = weft_domain::RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
        let ready = weft_domain::BuildEnd::Ready;
        state.deployments().finish(&project.id, &id, ready, Vec::new(), None, None).await.unwrap();
    }
}

/// `shop`, its production built from `main` and a preview of `cart`, and the services `shop-db` and `other-db`.
async fn shop() -> (State, Router) {
    let state = state();
    let app = router(state.clone());
    built(&state, &app, "shop").await;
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

/// The catalog has nothing to provision yet, so what the use case refuses is answered here as the route would.
#[tokio::test]
async fn a_service_no_server_can_run_is_refused_with_a_code_a_program_can_act_on() {
    let on = || ServerId::parse("srv_1").unwrap();
    for (refusal, code) in [
        (MarketplaceError::NoServer("srv_9".to_owned()), StatusCode::NOT_FOUND),
        (MarketplaceError::NoServerYet, StatusCode::CONFLICT),
        (MarketplaceError::NothingToLink, StatusCode::BAD_REQUEST),
        (MarketplaceError::CannotRunOn { server: on(), why: CannotRun::Offline }, StatusCode::CONFLICT),
        (MarketplaceError::NoneCanRunIt(vec![(on(), CannotRun::Draining)]), StatusCode::CONFLICT),
    ] {
        assert_eq!(Failure::from(refusal.clone()).into_response().status(), code, "{refusal}");
    }
    let app = router(state());
    let body = |more: Value| {
        let mut body = json!({"template": "neon", "name": "shop-db"});
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        Some(body)
    };
    for more in [json!({}), json!({"server": "srv_9"}), json!({"server": null})] {
        let (status, said) = authed(&app, Method::POST, "/v1/marketplace/services", body(more)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{said}");
        assert!(said["message"].as_str().unwrap().contains("coming soon"), "whatever the server: {said}");
    }
}

#[tokio::test]
async fn a_list_and_a_show_say_since_when_nothing_is_known_of_a_service() {
    let mut state = state();
    let clock = std::sync::Arc::new(ManualClock::at(1_000_000));
    state.clock = clock.clone();
    let (team, on) = (TeamId::first(), ServerId::parse("srv_1").unwrap());
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) };
    state.servers.seen(&on, &team, &report, Timestamp::from_millis(1_000_000)).await.unwrap();
    let service = weft_testkit::marketplace_store::service(team.as_str(), "shop-db", "svc_1");
    let service = MarketplaceService { status: ServiceStatus::Running, server: Some(on), ..service };
    state.marketplace.create(service).await.unwrap();
    let app = router(state);
    for silent in [Value::Null, json!(1_000_000)] {
        let (_, listed) = authed(&app, Method::GET, "/v1/marketplace/services", None).await;
        let (_, shown) = authed(&app, Method::GET, "/v1/marketplace/services/shop-db", None).await;
        assert_eq!(listed, json!([shown]));
        assert_eq!((&shown["server"], &shown["status"]), (&json!("srv_1"), &json!("running")), "{shown}");
        assert_eq!(shown["server_silent_since"], silent);
        clock.advance(std::time::Duration::from_secs(60));
    }
}

const BUCKET: &str = "/v1/marketplace/services/shop-db/backup";
const TEAM_SECRET: &str = "made-up-team-secret";

/// `body` as it is sent, all of another bucket's fields in it but `without`.
fn another(without: &str) -> Value {
    let mut body = json!({"endpoint": "https://s3.example.com", "region": "auto", "bucket": "another",
        "access_key": "AKIAANOTHER", "secret": TEAM_SECRET});
    body.as_object_mut().unwrap().remove(without);
    body
}

#[tokio::test]
async fn a_service_is_backed_up_to_the_teams_own_bucket_or_another_and_never_to_both_or_neither() {
    let buckets = std::sync::Arc::new(weft_adapter_fakes::FakeBuckets::default());
    buckets.make("shared", "AKIATEAM", TEAM_SECRET);
    buckets.make("another", "AKIAANOTHER", TEAM_SECRET);
    let state = state().with_buckets(buckets);
    let app = router(state.clone());
    keep_service(&state, "shop-db").await;
    let own = json!({"own_bucket": true, "schedule": "0 4 * * *"});

    let (status, refused) = authed(&app, Method::PUT, BUCKET, Some(own.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert!(refused.to_string().contains("connect one with `weft storage connect`"), "{refused}");

    let place = weft_domain::BucketPlace::parse("https://s3.example.com", "auto", "shared", None).unwrap();
    state
        .storage(&TeamId::first())
        .connect(&state.buckets, place.clone(), "AKIATEAM", TEAM_SECRET)
        .await
        .unwrap();
    let mut both = another("prefix");
    both["own_bucket"] = json!(true);
    for (body, says) in [
        (json!({}), "endpoint, region, bucket, access_key, secret too"),
        (json!({"schedule": "0 4 * * *"}), "endpoint, region, bucket, access_key, secret too"),
        (another("region"), "give another's region too"),
        (another("secret"), "give another's secret too"),
        (both, "leave out endpoint"),
        (json!({"own_bucket": true, "prefix": "dumps"}), "leave out endpoint"),
    ] {
        let (status, refused) = authed(&app, Method::PUT, BUCKET, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
        assert!(
            refused.to_string().contains(says) && !refused.to_string().contains(TEAM_SECRET),
            "{refused}"
        );
        let (_, shown) = authed(&app, Method::GET, "/v1/marketplace/services/shop-db", None).await;
        assert_eq!((&shown["has_backup_config"], &shown["backup_bucket"]), (&json!(false), &Value::Null));
    }

    let (_, set) = authed(&app, Method::PUT, BUCKET, Some(own.clone())).await;
    assert_eq!(
        (&set["bucket_changed"], &set["backup_schedule"]),
        (&Value::Null, &json!("0 4 * * *")),
        "{set}"
    );
    assert!(state.storage(&TeamId::first()).disconnect().await.unwrap());
    let (_, shown) = authed(&app, Method::GET, "/v1/marketplace/services/shop-db", None).await;
    let (_, listed) = authed(&app, Method::GET, "/v1/marketplace/services", None).await;
    for shown in [&shown, &listed[0]] {
        assert_eq!((&shown["bucket_changed"], &shown["backup_bucket"]), (&json!(true), &json!("shared")));
    }
    state.storage(&TeamId::first()).connect(&state.buckets, place, "AKIATEAM", TEAM_SECRET).await.unwrap();

    for (body, bucket, is_own) in [(own, "shared", json!(true)), (another("prefix"), "another", Value::Null)]
    {
        let (status, set) = authed(&app, Method::PUT, BUCKET, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{set}");
        let (_, listed) = authed(&app, Method::GET, "/v1/marketplace/services", None).await;
        for shown in [&set, &listed[0]] {
            assert_eq!((&shown["backup_bucket"], &shown["own_bucket"]), (&json!(bucket), &is_own), "{shown}");
            assert_eq!(shown["bucket_changed"], Value::Null, "{shown}");
            assert!(
                !shown.to_string().contains("AKIA") && !shown.to_string().contains(TEAM_SECRET),
                "{shown}"
            );
        }
    }
}

/// No template of the catalog says any of it yet, so one is made that does.
#[tokio::test]
async fn a_service_people_open_says_its_address_and_a_postgres_not_a_word_more() {
    let state = state();
    keep_service(&state, "shop-db").await;
    let shown = state.marketplace().show(&TeamId::first(), "shop-db").await.unwrap();
    let said = |shown: &ShownService| serde_json::to_value(view(shown, "weft.cx")).unwrap();
    for word in ["address", "newer_image", "backup_holds"] {
        assert_eq!(said(&shown).get(word), None);
    }
    let neon = catalog_entry(&shown.service.template).unwrap();
    assert_eq!(serde_json::to_value(catalog_item(&neon.into())).unwrap().get("backup_holds"), None);

    let made = ServiceTemplate {
        door: Some(Door { sign_in_name: "opencode", query_parameter: Some("auth_token") }),
        updates_in_place: true,
        backup_holds: Some("A backup holds your provider keys."),
        ..neon.clone()
    };
    let mut shown = shown.as_said_by(&made);
    let host = service_host(&shown.service.name, &shown.service.id, "weft.cx");
    assert_eq!(said(&shown)["address"], json!(format!("https://{host}")));
    assert_eq!(said(&shown)["backup_holds"], json!("A backup holds your provider keys."));
    assert_eq!(said(&shown).get("newer_image"), None, "it runs the template's");
    shown.service.image = Some("opencode@sha256:0f".to_owned());
    assert_eq!(said(&shown.as_said_by(&made))["newer_image"], json!(true));
    let listed = serde_json::to_value(catalog_item(&(&made).into())).unwrap();
    assert_eq!(listed["backup_holds"], json!("A backup holds your provider keys."));
}

#[tokio::test]
async fn the_catalog_says_what_memory_an_app_with_a_template_takes() {
    let (_, catalog) = authed(&router(state()), Method::GET, "/v1/marketplace/catalog", None).await;
    let takes: Vec<_> = catalog
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|app| Some((app["id"].as_str()?, app.get("memory_mb")?.as_u64()?)))
        .collect();
    // Of the rest nothing is known until each has a template, so none is guessed at.
    assert_eq!(takes, [("neon", 512)]);
}
