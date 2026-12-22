//! What waits for the plan (decision 0087): a new build once the team's first app is live, a push's build, and a
//! third server. What the team already has keeps running.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE, TestMessageAuth};
use weft_application::{CloudError, ConnectError, PlanError};
use weft_domain::{BuildEnd, NeedsPlan, RevisionId, TeamId};
use weft_ports::MessageAuth;

use super::super::failure::Failure;
use super::super::router;
use super::super::tests::{State, TOKEN, agent, authed, call, state};
use super::tests::{SECRET, billing, paid};

const FIRST_APP_LIVE: &str =
    "Your first app is live. Add a card to keep deploying: $5 a month with 2 servers (weft billing checkout)";

/// Deploys `branch` of shop and has its build succeed.
async fn built(app: &axum::Router, state: &State, branch: &str) {
    let body = json!({"branch": branch});
    let (status, started) = authed(app, Method::POST, "/v1/projects/shop/deployments", Some(body)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
    let id = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
    state.deployments().finish(&project.id, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
}

fn billed() -> (State, axum::Router, Arc<FakeStripe>) {
    let stripe = Arc::new(FakeStripe::default());
    let state = state().with_stripe(stripe.clone(), SECRET, PLAN_PRICE);
    let app = router(state.clone());
    (state, app, stripe)
}

#[tokio::test]
async fn a_team_whose_first_app_is_live_needs_the_plan_for_a_new_build_and_a_dry_run_says_so() {
    let (state, app, stripe) = billed();
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    built(&app, &state, "main").await;
    for body in [json!({"branch": "feature/login"}), json!({"branch": "feature/login", "dry_run": true})] {
        let (status, refused) =
            authed(&app, Method::POST, "/v1/projects/shop/deployments", Some(body.clone())).await;
        assert_eq!(status, StatusCode::PAYMENT_REQUIRED, "{body}: {refused}");
        assert_eq!(
            (refused["code"].as_str(), refused["message"].as_str()),
            (Some("billing_required"), Some(FIRST_APP_LIVE))
        );
    }
    let (_, listed) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(listed.as_array().map(Vec::len), Some(1), "nothing was queued: {listed}");
    assert_eq!(paid(&app, &stripe).await.0, StatusCode::OK);
    built(&app, &state, "feature/login").await;
}

/// `asked` of `uri` under one idempotency key, as a client that sends it again does: its status and body.
async fn keyed(app: &axum::Router, uri: &str, asked: &Value) -> (StatusCode, Value) {
    let request = Request::post(uri)
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("content-type", "application/json")
        .header(weft_contracts::IDEMPOTENCY_KEY_HEADER, uri.replace('/', "-"))
        .body(Body::from(asked.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    (status, serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap())
}

/// Refused for want of a card, a deploy before it is begun and a third server as it is written: the client that sends
/// the same request again once there is one is served, and once.
#[tokio::test]
async fn what_waited_for_a_card_goes_through_under_the_key_it_was_refused_with() {
    let (state, app, stripe) = billed();
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    built(&app, &state, "main").await;
    for server in ["srv_1", "srv_2"] {
        assert_eq!(agent(&app, "/v1/agent/claim", json!({"server": server})).await.0, StatusCode::OK);
    }
    let asked = [
        ("/v1/projects/shop/deployments", json!({"branch": "feature/login"})),
        ("/v1/servers", json!({"host": "203.0.113.9"})),
    ];
    for (uri, body) in &asked {
        assert_eq!(keyed(&app, uri, body).await.0, StatusCode::PAYMENT_REQUIRED, "{uri}");
    }
    assert_eq!(paid(&app, &stripe).await.0, StatusCode::OK);
    for (uri, body) in &asked {
        let (status, first) = keyed(&app, uri, body).await;
        assert!(status.is_success(), "{uri}: {status} {first}");
        assert_eq!(keyed(&app, uri, body).await, (status, first), "{uri}: done once");
    }
}

/// A signed push of `after` to `branch` of acme/shop, and what the webhook answers.
async fn pushed(app: &axum::Router, github: &TestMessageAuth, branch: &str) -> Value {
    let body =
        json!({"ref": format!("refs/heads/{branch}"), "after": "1a2b3c0000000000000000000000000000000000",
        "deleted": false, "repository": {"full_name": "acme/shop"}})
        .to_string();
    let tag: String = github.sign(body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    let request = Request::post("/v1/webhooks/github")
        .header("x-github-event", "push")
        .header("x-hub-signature-256", format!("sha256={tag}"))
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn a_push_waits_for_the_plan_and_the_activity_log_says_why() {
    let stripe = Arc::new(FakeStripe::default());
    let github = TestMessageAuth::new("github-secret");
    let state = state().with_stripe(stripe, SECRET, PLAN_PRICE).with_github_webhook(github.clone());
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    built(&app, &state, "main").await;
    let answer = pushed(&app, &github, "feature/login").await;
    assert_eq!(answer, json!({"deployments": [], "held": [{"project": "shop", "waits": FIRST_APP_LIVE}]}));
    let (_, activity) = authed(&app, Method::GET, "/v1/activity", None).await;
    let held = activity.as_array().unwrap().iter().find(|a| a["by"] == "github").expect("it is logged");
    assert_eq!(
        (held["what"].as_str(), held["why"].as_str()),
        (Some("held back a push to feature/login of shop"), Some(FIRST_APP_LIVE))
    );
}

/// The next job of srv_1's, built.
async fn builds_one(app: &axum::Router) -> bool {
    let (_, claimed) = agent(app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let Some(id) = claimed["job"]["id"].as_str() else { return false };
    let done = json!({"server": "srv_1", "succeeded": true});
    let (status, said) = agent(app, &format!("/v1/agent/jobs/{id}/report"), done).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    true
}

/// One push to a repository two projects build reaches both before either is live.
#[tokio::test]
async fn a_push_two_projects_build_puts_one_live_without_a_card() {
    let github = TestMessageAuth::new("github-secret");
    let state = state()
        .with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE)
        .with_github_webhook(github.clone());
    let app = router(state);
    for name in ["shop", "admin"] {
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": name, "repo": "acme/shop"}))).await;
    }
    let hook =
        json!({"url": "https://hooks.example.com/weft", "events": ["deploy.succeeded", "deploy.failed"]});
    let (_, hook) = authed(&app, Method::POST, "/v1/hooks", Some(hook)).await;
    let answer = pushed(&app, &github, "main").await;
    assert_eq!(answer["deployments"].as_array().map(Vec::len), Some(2), "{answer}");
    while builds_one(&app).await {}
    let mut stand = Vec::new();
    for name in ["shop", "admin"] {
        let (_, list) = authed(&app, Method::GET, &format!("/v1/projects/{name}/deployments"), None).await;
        stand.push((list[0]["status"].clone(), list[0]["error"].clone()));
    }
    stand.sort_by_key(|(status, _)| status.to_string());
    assert_eq!(stand, [(json!("failed"), json!(FIRST_APP_LIVE)), (json!("ready"), Value::Null)]);
    let (_, activity) = authed(&app, Method::GET, "/v1/activity", None).await;
    let held = activity.as_array().unwrap().iter().find(|a| a["by"] == "weft").expect("it is logged");
    assert_eq!(held["why"], FIRST_APP_LIVE, "{held}");
    let sent = format!("/v1/hooks/{}/deliveries", hook["id"].as_str().unwrap());
    let (_, sent) = authed(&app, Method::GET, &sent, None).await;
    let events: Vec<_> =
        sent.as_array().unwrap().iter().map(|sent| sent["event"].as_str().unwrap()).collect();
    assert_eq!(
        events,
        ["deploy.failed", "deploy.succeeded"],
        "the newest first: each end is told, held back or not"
    );
}

#[tokio::test]
async fn deleting_the_free_app_makes_room_for_another() {
    let (_, app, _) = billed();
    for name in ["shop", "blog"] {
        let made = json!({"name": name, "repo": "acme/shop"});
        authed(&app, Method::POST, "/v1/projects", Some(made)).await;
        let deploys = format!("/v1/projects/{name}/deployments");
        let (status, said) = authed(&app, Method::POST, &deploys, None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{name}: {said}");
        assert!(builds_one(&app).await);
        let (_, list) = authed(&app, Method::GET, &deploys, None).await;
        assert_eq!(list[0]["status"], "ready", "{name}: {list}");
        let (status, refused) = authed(&app, Method::POST, &deploys, None).await;
        assert_eq!(
            (status, refused["message"].as_str()),
            (StatusCode::PAYMENT_REQUIRED, Some(FIRST_APP_LIVE))
        );
        let (status, said) = authed(&app, Method::DELETE, &format!("/v1/projects/{name}"), None).await;
        assert_eq!(status, StatusCode::OK, "{name}: {said}");
    }
}

#[tokio::test]
async fn a_third_server_needs_the_plan() {
    let (app, stripe) = billing();
    for server in ["srv_1", "srv_2"] {
        assert_eq!(agent(&app, "/v1/agent/claim", json!({"server": server})).await.0, StatusCode::OK);
    }
    let third = json!({"host": "203.0.113.9"});
    let (status, refused) = call(&app, Method::POST, "/v1/servers", Some(third.clone()), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::PAYMENT_REQUIRED, "{refused}");
    assert_eq!(
        refused["message"],
        "A third server needs a plan: $5 a month with 2 servers, $3 for each after (weft billing checkout)"
    );
    assert_eq!(paid(&app, &stripe).await.0, StatusCode::OK);
    let (status, connected) = call(&app, Method::POST, "/v1/servers", Some(third), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED, "{connected}");
}

/// The same refusal, word for word, code and status, wherever it is found: before a server is asked for, or by the store
/// that counts again as it keeps one.
#[test]
fn a_server_the_store_refuses_reads_as_one_refused_before() {
    let said = |failure: Failure| format!("{failure:?}");
    let before = said(PlanError::NeedsPlan(NeedsPlan::ThirdServer).into());
    assert!(before.contains("BillingRequired"), "{before}");
    assert_eq!(said(ConnectError::NeedsPlan(NeedsPlan::ThirdServer).into()), before);
    assert_eq!(said(CloudError::NeedsPlan(NeedsPlan::ThirdServer).into()), before);
}

/// A control plane that does not bill holds nothing back, however many servers and apps a team has.
#[tokio::test]
async fn a_control_plane_that_does_not_bill_holds_nothing_back() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    built(&app, &state, "main").await;
    built(&app, &state, "feature/login").await;
    for server in ["srv_1", "srv_2"] {
        agent(&app, "/v1/agent/claim", json!({"server": server})).await;
    }
    let (status, _) =
        call(&app, Method::POST, "/v1/servers", Some(json!({"host": "203.0.113.9"})), Some(TOKEN)).await;
    assert_eq!(status, StatusCode::CREATED);
}
