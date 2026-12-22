//! Takedowns over HTTP (decision 0089): what a project taken down loses (its routes, its deploys) and says, until it
//! is put back; the operator's alone, which every other token tries and is refused; and the name screen, on a control
//! plane open to sign-up alone.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_application::RawReport;
use weft_domain::TeamId;

use super::router;
use super::tests::{AGENT_TOKEN, TOKEN, authed, call, project_with_builds, state};

const TAKEDOWN: &str = "/v1/abuse/takedowns/shop";

async fn hosts(app: &axum::Router) -> Vec<String> {
    let (_, table) = call(app, Method::GET, "/v1/agent/routes", None, Some(AGENT_TOKEN)).await;
    let routes = table["routes"].as_array().cloned().unwrap_or_default();
    routes.iter().filter_map(|r| r["host"].as_str().map(str::to_owned)).collect()
}

#[tokio::test]
async fn a_project_taken_down_has_no_routes_and_no_deploys_and_says_why_until_it_is_put_back() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    assert!(hosts(&app).await.contains(&"shop-1757ems0.weft.test".to_owned()));
    let reason = json!({"reason": " Phishing for a bank's customers "});
    let (status, down) = authed(&app, Method::POST, TAKEDOWN, Some(reason)).await;
    assert_eq!(status, StatusCode::OK, "{down}");
    assert_eq!((&down["project"], &down["by"]), (&json!("shop"), &json!("operator")));
    let said = "taken down by this control plane's operator: Phishing for a bank's customers";
    assert_eq!(down["said"], said);
    assert!(
        hosts(&app).await.iter().all(|host| !host.contains("shop-1757ems0.weft.test")),
        "no route of shop's"
    );
    let (_, shown) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shown["taken_down"]["said"], said);
    let (status, refused) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")));
    assert!(refused["message"].as_str().unwrap().starts_with(&format!("shop was {said}.")), "{refused}");
    let (_, listed) = authed(&app, Method::GET, "/v1/abuse", None).await;
    assert_eq!(listed["taken_down"][0]["reason"], "Phishing for a bank's customers");
    let (status, back) = authed(&app, Method::DELETE, TAKEDOWN, None).await;
    assert_eq!((status, back), (StatusCode::OK, json!({"project": "shop"})));
    assert!(hosts(&app).await.contains(&"shop-1757ems0.weft.test".to_owned()), "its routes are back");
    let (_, shown) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(shown.get("taken_down"), None, "{shown}");
    let (status, _) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
}

/// Deleted, it would be made again under its name in a minute, with nothing against it; and what it was reported for
/// is the operator's to close, whether the app is there or not.
#[tokio::test]
async fn a_project_taken_down_is_not_its_teams_to_delete_and_its_reports_outlive_it() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    authed(&app, Method::POST, TAKEDOWN, Some(json!({"reason": "Phishing"}))).await;
    let (status, refused) = authed(&app, Method::DELETE, "/v1/projects/shop", None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::FORBIDDEN, Some("forbidden")));
    let why = refused["message"].as_str().unwrap();
    assert!(why.ends_with("It can be deleted once the operator has put it back."), "{why}");
    let (_, listed) = authed(&app, Method::GET, "/v1/abuse", None).await;
    assert_eq!(listed["taken_down"][0]["project"], "shop", "still down: {listed}");
    authed(&app, Method::DELETE, TAKEDOWN, None).await;
    let raw = RawReport {
        address: "https://shop-1757ems0.weft.test/login",
        reason: "phishing",
        details: "It asked for my card",
        contact: None,
    };
    state.abuse_reports().report(raw).await.unwrap();
    let (status, gone) = authed(&app, Method::DELETE, "/v1/projects/shop", None).await;
    assert_eq!(status, StatusCode::OK, "{gone}");
    let (_, listed) = authed(&app, Method::GET, "/v1/abuse", None).await;
    let report = &listed["reports"][0];
    assert_eq!((&report["project"], &report["deleted"]), (&json!("shop"), &json!(true)), "{listed}");
}

/// As the CLI and MCP send what the operator pasted: one segment of the path, its slashes escaped.
#[tokio::test]
async fn takes_down_the_project_an_escaped_address_or_team_and_name_says() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let team = TeamId::first();
    for said in ["https%3A%2F%2Fshop-1757ems0.weft.test%2Flogin%3Fa%3Db", &format!("{team}%2Fshop")] {
        let path = format!("/v1/abuse/takedowns/{said}");
        let (status, down) = authed(&app, Method::POST, &path, Some(json!({"reason": "Phishing"}))).await;
        assert_eq!((status, &down["project"]), (StatusCode::OK, &json!("shop")), "{said}: {down}");
        let (status, back) = authed(&app, Method::DELETE, &path, None).await;
        assert_eq!((status, back), (StatusCode::OK, json!({"project": "shop"})), "{said}");
    }
}

#[tokio::test]
async fn says_what_it_cannot_do_with_the_code_a_script_branches_on() {
    let (app, _) = project_with_builds(&[]).await;
    let (status, refused) = authed(&app, Method::POST, TAKEDOWN, Some(json!({"reason": "  "}))).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_input")));
    let missing = authed(&app, Method::POST, "/v1/abuse/takedowns/blog", Some(json!({"reason": "x"}))).await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND, "{}", missing.1);
    let (status, refused) = authed(&app, Method::DELETE, TAKEDOWN, None).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")), "not down");
    let dismissed = authed(&app, Method::POST, "/v1/abuse/reports/abr_9/dismiss", Some(json!({}))).await;
    assert_eq!(dismissed.0, StatusCode::NOT_FOUND, "{}", dismissed.1);
}

#[tokio::test]
async fn refuses_every_abuse_operation_to_a_member_an_agent_token_and_the_servers_token() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let made = json!({"name": "claude", "project": "shop"});
    let (_, made) = authed(&app, Method::POST, "/v1/tokens", Some(made)).await;
    let agent = made["token"].as_str().unwrap().to_owned();
    let team = TeamId::first();
    let (login, _) = state.accounts().add_member(&team, "octocat").await.unwrap();
    let member =
        state.accounts().issue_token(&team, &weft_testkit::github_account(&login)).await.unwrap().token;
    let operations = [
        (Method::GET, "/v1/abuse", None),
        (Method::POST, TAKEDOWN, Some(json!({"reason": "Phishing"}))),
        (Method::DELETE, TAKEDOWN, None),
        (Method::POST, "/v1/abuse/reports/abr_1/dismiss", Some(json!({}))),
    ];
    for (who, token) in [("a member", member.as_str()), ("an agent token", &agent)] {
        for (method, path, body) in &operations {
            let (status, refused) = call(&app, method.clone(), path, body.clone(), Some(token)).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{who}: {method} {path}: {refused}");
        }
    }
    let servers = call(&app, Method::POST, TAKEDOWN, Some(json!({"reason": "x"})), Some(AGENT_TOKEN)).await;
    assert_eq!(servers.0, StatusCode::UNAUTHORIZED, "the servers' own token reaches the agent API alone");
    let (_, shown) = call(&app, Method::GET, "/v1/projects/shop", None, Some(TOKEN)).await;
    assert_eq!(shown.get("taken_down"), None, "nobody took it down: {shown}");
}

#[tokio::test]
async fn screens_names_that_read_like_a_sign_in_page_only_when_open_to_sign_up() {
    let create = |name: &str| Some(json!({"name": name, "repo": "acme/shop"}));
    let closed = router(state());
    let (status, _) = authed(&closed, Method::POST, "/v1/projects", create("paypal-login")).await;
    assert_eq!(status, StatusCode::CREATED, "a control plane of one's own names what it likes");
    let mut open = state();
    open.open_sign_up = true;
    let open = router(open);
    let (status, refused) = authed(&open, Method::POST, "/v1/projects", create("paypal-login")).await;
    assert_eq!((status, refused["code"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_input")));
    assert_eq!(
        refused["message"],
        Value::from("paypal-login reads like PayPal's sign-in page, which a name here cannot: pick another.")
    );
    let (status, _) = authed(&open, Method::POST, "/v1/projects", create("paypal-checkout-demo")).await;
    assert_eq!(status, StatusCode::CREATED);
}
