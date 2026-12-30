//! Calls inside a team's private networks (decision 0167), through the whole router: which app a call reaches, the
//! header the server signs naming who called, and the calls and forgeries it refuses, each tried as the app or the
//! visitor that would make it.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::time::Instant;
use tower::ServiceExt;
use weft_adapter_crypto::{Ed25519Check, Ed25519Signer, IdentityKey};
use weft_adapter_fakes::ManualClock;
use weft_contracts::{CALLER_HEADER, CallerClaims, Calls, IDENTITY_KEY_FILE};
use weft_domain::ProjectSlug;
use weft_domain::network::Side;
use weft_ports::{SignatureCheck, Signer};
use weft_testkit::TempDir;

use super::{Caller, decide};
use crate::{RouterState, router};

pub(crate) const NOW: u64 = 1_796_400_000_000;
const WEB: &str = "web.weft.test";
const WEB_LOGIN: &str = "feature-login--web.preview.test";
const API: &str = "api.weft.test";
const API_LOGIN: &str = "feature-login--api.preview.test";
const ADMIN: &str = "admin.weft.test";

/// Whether a call asked at `began` was held for `wait`.
pub(super) fn held_for(wait: Duration, began: Instant) -> bool {
    // ast-grep-ignore: test-limit-counts-a-halt -- the router holds it by the real clock.
    began.elapsed() >= wait
}

/// An app that answers with the host it was asked for and every caller header it was sent, or `-`.
async fn app_saying_who_called() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let host = request.headers().get("host").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
        let sent: Vec<&str> =
            request.headers().get_all(CALLER_HEADER).iter().filter_map(|v| v.to_str().ok()).collect();
        format!("{host} {}", if sent.is_empty() { "-".to_owned() } else { sent.join(" + ") })
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

fn app(project: &str, name: &str, revision: &str, branch: Option<&str>, host: &str) -> Value {
    let environment = if branch.is_some() { "preview" } else { "production" };
    json!({"project": project, "name": name, "revision": revision, "environment": environment,
           "branch": branch, "server": "srv_a", "host": host})
}

/// acme's projects: web and api share the network `shop`; admin is in none. api is private; web has a preview of
/// feature/login, as api does, and one of docs, which api has not. Previews ask for sign-in.
pub(crate) fn calls(previews_reach_production: bool) -> Value {
    json!({
        "team": "team_acme",
        "projects": [{"id": "prj_web", "name": "web"}, {"id": "prj_api", "name": "api"},
                     {"id": "prj_admin", "name": "admin"}],
        "networks": [{"name": "shop", "projects": ["prj_api", "prj_web"],
                      "previews_reach_production": previews_reach_production}],
        "apps": [
            app("prj_web", "web", "rev_web_1", None, WEB),
            app("prj_web", "web", "rev_web_2", Some("feature/login"), WEB_LOGIN),
            app("prj_web", "web", "rev_web_3", Some("docs"), "docs--web.preview.test"),
            app("prj_api", "api", "rev_api_1", None, API),
            app("prj_api", "api", "rev_api_2", Some("feature/login"), API_LOGIN),
        ]
    })
}

fn route(host: &str, project: &str, revision: &str, environment: &str) -> Value {
    json!({"host": host, "project": project, "revision": revision, "environment": environment})
}

/// A router's data for acme, every app answering with who called it.
pub(crate) async fn data(previews_reach_production: bool) -> TempDir {
    let dir = TempDir::new("router-calls");
    let signer = Ed25519Signer::ephemeral();
    let table = json!({
        "routes": [route(WEB, "prj_web", "rev_web_1", "production"),
                   route(WEB_LOGIN, "prj_web", "rev_web_2", "preview"),
                   route(ADMIN, "prj_admin", "rev_admin_1", "production")],
        "private": [route(API, "prj_api", "rev_api_1", "production"),
                    route(API_LOGIN, "prj_api", "rev_api_2", "preview")],
        "sign_in": {"url": "http://cp.test", "key": signer.public_key(), "members": ["octocat"]},
        "calls": calls(previews_reach_production)
    });
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "node server.js", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    let mut upstreams = serde_json::Map::new();
    for (project, revision) in [
        ("prj_web", "rev_web_1"),
        ("prj_admin", "rev_admin_1"),
        ("prj_api", "rev_api_1"),
        ("prj_api", "rev_api_2"),
    ] {
        std::fs::create_dir_all(dir.path().join(format!("builds/{project}/{revision}"))).unwrap();
        let deploy = dir.path().join(format!("builds/{project}/{revision}.deploy.json"));
        std::fs::write(deploy, spec.to_string()).unwrap();
        upstreams.insert(format!("{project}/{revision}"), app_saying_who_called().await.into());
    }
    std::fs::write(dir.path().join("upstreams.json"), json!({"upstreams": upstreams}).to_string()).unwrap();
    dir
}

pub(super) fn state(dir: &TempDir) -> Arc<RouterState> {
    Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)))
}

/// What a request to `host` answered: made by the app running `caller`'s revision, or by a visitor without one.
async fn asked(
    state: &Arc<RouterState>,
    caller: Option<&str>,
    host: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, String) {
    let mut request = Request::builder().uri("/orders").header("host", host);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::empty()).unwrap();
    if let Some(revision) = caller {
        request.extensions_mut().insert(Caller { revision: revision.to_owned(), from: None });
    }
    answered(state, request).await
}

pub(super) async fn answered(state: &Arc<RouterState>, request: Request) -> (StatusCode, String) {
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    (status, String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap())
}

/// The caller the server's key signed in `told`, for `host`.
fn signed_caller(dir: &TempDir, told: &str, host: &str) -> CallerClaims {
    let (sent_host, token) = told.split_once(' ').unwrap();
    assert_eq!(sent_host, host, "the app is asked at its own host");
    assert!(!token.contains('+'), "a caller header the server did not sign went on beside it: {token}");
    let key = IdentityKey::kept_at(&dir.path().join(IDENTITY_KEY_FILE)).unwrap();
    let (kid, claims) = CallerClaims::decode(token, |signed, signature| {
        Ed25519Check.verify(&key.public_key(), signed, signature)
    })
    .unwrap_or_else(|| panic!("the server's key does not check {token}"));
    assert_eq!(kid, key.kid());
    assert!(claims.holds(host, NOW), "{claims:?}");
    claims
}

fn parsed(calls: &Value) -> Calls {
    serde_json::from_value(calls.clone()).unwrap()
}

fn slug(name: &str) -> ProjectSlug {
    ProjectSlug::parse(name).unwrap()
}

#[test]
fn a_call_reaches_production_from_production_and_the_same_branch_from_a_preview() {
    let calls = parsed(&calls(false));
    let production = decide(&calls, "rev_web_1", &slug("api")).unwrap();
    assert_eq!((production.side, production.host.as_str()), (Side::Production, API));
    let preview = decide(&calls, "rev_web_2", &slug("api")).unwrap();
    assert_eq!((preview.side, preview.host.as_str()), (Side::Preview("feature/login".to_owned()), API_LOGIN));
}

#[test]
fn a_preview_with_no_twin_is_refused_unless_its_network_lets_previews_reach_production() {
    let (status, why) = decide(&parsed(&calls(false)), "rev_web_3", &slug("api")).unwrap_err();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(why, "api has no preview of docs, and shop keeps previews from production.");
    let reached = decide(&parsed(&calls(true)), "rev_web_3", &slug("api")).unwrap();
    assert_eq!((reached.side, reached.host.as_str()), (Side::Preview("docs".to_owned()), API));
}

#[test]
fn refuses_a_call_to_a_project_no_network_shares_or_the_team_does_not_have() {
    let calls = parsed(&calls(false));
    assert_eq!(
        decide(&calls, "rev_web_1", &slug("admin")).unwrap_err(),
        (StatusCode::FORBIDDEN, "web shares no network with admin.".to_owned())
    );
    let (status, _) = decide(&calls, "rev_web_1", &slug("billing")).unwrap_err();
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = decide(&calls, "rev_admin_1", &slug("api")).unwrap_err();
    assert_eq!(status, StatusCode::FORBIDDEN, "admin's app is in no network, so its port calls nothing");
}

#[tokio::test]
async fn tells_the_app_which_deployment_called_in_a_header_the_servers_key_checks() {
    let dir = data(false).await;
    let state = state(&dir);
    let (status, told) = asked(&state, Some("rev_web_1"), "api.internal", &[]).await;
    assert_eq!(status, StatusCode::OK, "{told}");
    let claims = signed_caller(&dir, &told, API);
    assert_eq!(claims.sub, "team:team_acme:project:web:environment:production");
    let (status, told) = asked(&state, Some("rev_web_2"), "API.internal:80", &[]).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a preview's call passes the sign-in its target asks people for: {told}"
    );
    let claims = signed_caller(&dir, &told, API_LOGIN);
    assert_eq!((claims.environment.as_str(), claims.branch.as_deref()), ("preview", Some("feature/login")));
    let mut lines: Vec<String> = state
        .access
        .closed(NOW + 60_000)
        .into_iter()
        .flat_map(|(_, lines)| lines)
        .map(|line| line.text)
        .collect();
    lines.sort();
    let saw = |caller: &str, host: &str| {
        format!("allowed a call from {caller} (a private network) from 127.0.0.1 at {host}: 1 request")
    };
    assert_eq!(lines, [saw("web's preview of feature/login", API_LOGIN), saw("web's production", API)]);
}

#[tokio::test]
async fn replaces_a_caller_header_the_calling_app_forges_with_the_servers_own() {
    let dir = data(false).await;
    let theirs = Ed25519Signer::ephemeral();
    let forged = CallerClaims::new(
        &weft_domain::TeamId::parse("team_acme").unwrap(),
        &slug("admin"),
        &Side::Production,
        API,
        NOW,
    )
    .encode("theirs", |signed| theirs.sign(signed));
    let (_, told) = asked(&state(&dir), Some("rev_web_1"), "api.internal", &[(CALLER_HEADER, &forged)]).await;
    assert_eq!(signed_caller(&dir, &told, API).project, "web");
}

#[tokio::test]
async fn drops_a_caller_header_a_visitor_sends() {
    let dir = data(false).await;
    let forged = format!("{}.{}.sig", "e30", "e30");
    let (status, told) = asked(&state(&dir), None, ADMIN, &[(CALLER_HEADER, &forged)]).await;
    assert_eq!((status, told.as_str()), (StatusCode::OK, "admin.weft.test -"));
}

#[tokio::test]
async fn answers_a_call_it_refuses_with_why_and_never_reaches_the_app() {
    let dir = data(false).await;
    let state = state(&dir);
    let (status, why) = asked(&state, Some("rev_web_1"), "admin.internal", &[]).await;
    assert_eq!((status, why.as_str()), (StatusCode::FORBIDDEN, "web shares no network with admin.\n"));
    let (status, why) = asked(&state, Some("rev_web_1"), ADMIN, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a caller port takes calls to <project>.internal alone: {why}");
}

#[tokio::test]
async fn names_an_app_in_no_network_and_the_project_it_called_when_it_refuses_the_call() {
    let dir = data(false).await;
    let state = state(&dir);
    let (status, why) = asked(&state, Some("rev_admin_1"), "api.internal", &[]).await;
    assert_eq!((status, why.as_str()), (StatusCode::FORBIDDEN, "admin shares no network with api.\n"));
    let (status, why) = asked(&state, Some("rev_gone"), "api.internal", &[]).await;
    let unknown = "This app is in none of its team's networks.\n";
    assert_eq!(
        (status, why.as_str()),
        (StatusCode::FORBIDDEN, unknown),
        "an app the router serves no route of"
    );
    let (status, why) = asked(&state, Some("rev_admin_1"), "billing.internal", &[]).await;
    assert_eq!((status, why.as_str()), (StatusCode::FORBIDDEN, unknown), "a project the team does not have");
}

#[tokio::test]
async fn serves_no_visitor_a_private_project_by_its_name_or_its_internal_one() {
    let dir = data(false).await;
    let state = state(&dir);
    for host in [API, API_LOGIN, "api.internal"] {
        let (status, said) = asked(&state, None, host, &[]).await;
        assert_eq!((status, said), (StatusCode::NOT_FOUND, format!("No app is deployed at {host}.\n")));
    }
}

/// Each access line `state` closed by the end of the minute: its project and what it says.
pub(super) fn access_lines(state: &RouterState) -> Vec<(String, String)> {
    let mut lines: Vec<(String, String)> = state
        .access
        .closed(NOW + 60_000)
        .into_iter()
        .flat_map(|(_, lines)| lines)
        .map(|line| (line.project, line.text))
        .collect();
    lines.sort();
    lines
}

#[tokio::test]
async fn counts_a_call_it_refuses_in_the_access_log_of_the_project_called() {
    let dir = data(false).await;
    let state = state(&dir);
    let refused = [
        ("rev_web_1", "admin.internal", StatusCode::FORBIDDEN),
        ("rev_admin_1", "api.internal", StatusCode::FORBIDDEN),
        ("rev_web_3", "api.internal", StatusCode::SERVICE_UNAVAILABLE),
        ("rev_web_1", "billing.internal", StatusCode::NOT_FOUND),
    ];
    for (caller, host, refusal) in refused {
        let (status, why) = asked(&state, Some(caller), host, &[]).await;
        assert_eq!(status, refusal, "{caller} calling {host}: {why}");
    }
    let refused = |project: &str, caller: &str, why: &str, host: &str| {
        let line = format!("refused a call from {caller} ({why}) from 127.0.0.1 at {host}: 1 request");
        (project.to_owned(), line)
    };
    assert_eq!(
        access_lines(&state),
        [
            refused("prj_admin", "web's production", "web shares no network with admin", ADMIN),
            refused("prj_api", "admin's production", "admin shares no network with api", API),
            refused(
                "prj_api",
                "web's preview of docs",
                "api has no preview of docs, and shop keeps previews from production",
                API
            ),
        ],
        "a call to a project the team does not have is counted nowhere"
    );
}

/// After a rollback, the newest build of production's branch answers at that branch's address alone.
#[tokio::test]
async fn counts_a_refused_call_as_productions_from_a_build_production_left_in_a_rollback() {
    let dir = data(false).await;
    let path = dir.path().join("routes.json");
    let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let mut newest = route("main--admin.preview.test", "prj_admin", "rev_admin_2", "preview");
    newest["runs_as_production"] = json!(true);
    table["routes"].as_array_mut().unwrap().push(newest);
    std::fs::write(&path, table.to_string()).unwrap();
    let state = state(&dir);
    let (status, _) = asked(&state, Some("rev_admin_2"), "api.internal", &[]).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let lines = access_lines(&state);
    assert!(lines.iter().any(|(_, line)| line.contains("admin's production")), "{lines:?}");
}
