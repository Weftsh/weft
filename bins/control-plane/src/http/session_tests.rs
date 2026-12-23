//! A browser's sign-in session on the API, and the dashboard's files (decision 0042): these try to act from
//! another site, with a session that is not a member's or has signed out, and to read outside the folder.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_domain::{GitHubLogin, GitHubUser, TeamId};
use weft_ports::ActivityStore;

use super::router;
use super::tests::{TOKEN, agent, call, state};
use crate::state::{AppState, Stores};

const HERE: &str = "http://cp.weft.test";

/// A browser signed in with GitHub as `login`: its session cookie.
pub(super) async fn signed_in<S: Stores>(state: &AppState<S>, login: &str) -> String {
    let login = GitHubLogin::parse(login).unwrap();
    let user = GitHubUser {
        id: weft_testkit::github_account(&login).id(),
        login,
        name: None,
        orgs: std::collections::BTreeSet::new(),
        teams: std::collections::BTreeSet::new(),
        admin_of: std::collections::BTreeSet::new(),
        created_at: None,
    };
    state.accounts().sign_in(user).await.unwrap()
}

pub(super) struct Sent {
    pub(super) status: StatusCode,
    pub(super) headers: axum::http::HeaderMap,
    pub(super) body: Vec<u8>,
}

impl Sent {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    pub(super) fn header(&self, name: header::HeaderName) -> String {
        self.headers.get(name).map(|v| v.to_str().unwrap().to_owned()).unwrap_or_default()
    }
}

pub(super) async fn send(
    app: &Router,
    method: Method,
    path: &str,
    headers: &[(header::HeaderName, &str)],
    body: Option<Value>,
) -> Sent {
    let mut request = Request::builder().method(method.clone()).uri(path);
    for (name, value) in headers {
        request = request.header(name, *value);
    }
    let body = match body {
        Some(json) => {
            request = request.header(header::CONTENT_TYPE, "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let response = app.clone().oneshot(request.body(body).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes().to_vec();
    super::tests::held_to_the_document(
        &method,
        path,
        status,
        &serde_json::from_slice(&body).unwrap_or(Value::Null),
    );
    Sent { status, headers, body }
}

pub(super) fn cookie(session: &str) -> String {
    format!("weft_session={session}")
}

#[tokio::test]
async fn a_members_browser_reads_and_changes_its_teams_projects_from_this_control_planes_pages() {
    let state = state();
    state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let session = signed_in(&state, "octocat").await;
    let app = router(state);
    let jar = cookie(&session);
    let create = json!({"name": "shop", "repo": "acme/shop"});
    let made = send(
        &app,
        Method::POST,
        "/v1/projects",
        &[(header::COOKIE, &jar), (header::ORIGIN, HERE)],
        Some(create),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED, "{:?}", made.json());
    let listed = send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, &jar)], None).await;
    assert_eq!(listed.status, StatusCode::OK);
    assert_eq!(listed.json()[0]["name"], "shop");
    let me = send(&app, Method::GET, "/v1/me", &[(header::COOKIE, &jar)], None).await;
    assert!(me.json().to_string().contains("octocat"), "{:?}", me.json());
}

#[tokio::test]
async fn refuses_a_change_another_site_makes_with_a_signed_in_browser() {
    let state = state();
    state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let session = signed_in(&state, "octocat").await;
    let app = router(state);
    let jar = cookie(&session);
    for origin in [Some("https://evil.example"), Some("http://cp.weft.test.evil.example"), Some("null"), None]
    {
        let mut headers = vec![(header::COOKIE, jar.as_str())];
        headers.extend(origin.map(|o| (header::ORIGIN, o)));
        let body = json!({"name": "shop", "repo": "acme/shop"});
        let refused = send(&app, Method::POST, "/v1/projects", &headers, Some(body)).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{origin:?}");
        assert_eq!(refused.json()["code"], "forbidden");
    }
    let listed = send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, &jar)], None).await;
    assert_eq!(listed.json(), json!([]), "nothing was made");
}

/// Every write there is, and one nobody has made yet: whatever the route, an app on a host beside the control plane's
/// (no other site to a browser, so the session cookie comes) makes no change with a signed-in browser.
#[tokio::test]
async fn no_write_takes_a_browsers_session_from_a_page_of_another_origin() {
    let state = state();
    state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let session = signed_in(&state, "octocat").await;
    let app = router(state);
    let jar = cookie(&session);
    let operations = weft_contracts::OPERATIONS.iter().map(|op| (op.method, op.path));
    let pages =
        ["/v1/auth/cli?port=50123&state=abcdef0123456789abcd", "/v1/auth/sign-out", "/oauth/authorize"];
    let pages = pages.into_iter().chain(["/v1/auth/join", "/report", "/v1/feedback", "/v1/not-made-yet"]);
    let writes: Vec<(Method, String)> = operations
        .filter(|(method, _)| *method != weft_contracts::Method::Get)
        .map(|(method, path)| (method.as_str().parse().unwrap(), path.replace(['{', '}'], "")))
        .chain(pages.map(|path| (Method::POST, path.to_owned())))
        .collect();
    assert!(writes.len() > 50, "the contract's writes: {}", writes.len());
    for (method, path) in writes {
        for origin in [Some("http://shop.weft.test"), None] {
            let mut headers = vec![(header::COOKIE, jar.as_str())];
            headers.extend(origin.map(|o| (header::ORIGIN, o)));
            let refused = send(&app, method.clone(), &path, &headers, None).await;
            assert_eq!(refused.status, StatusCode::FORBIDDEN, "{method} {path} from {origin:?}");
            assert_eq!(refused.header(header::LOCATION), "", "{method} {path}");
        }
    }
}

#[tokio::test]
async fn a_session_acts_for_nobody_once_its_person_is_on_no_team_or_has_signed_out() {
    let state = state();
    let stranger = signed_in(&state, "monalisa").await;
    for login in ["octocat", "hubot"] {
        state.accounts().add_member(&TeamId::first(), login).await.unwrap();
    }
    let session = signed_in(&state, "octocat").await;
    let removed = cookie(&signed_in(&state, "hubot").await);
    let app = router(state);
    let projects = |jar: String| {
        let app = app.clone();
        async move { send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, &jar)], None).await }
    };
    assert_eq!(projects(removed.clone()).await.status, StatusCode::OK, "a member, for now");
    let gone = call(&app, Method::DELETE, "/v1/members/hubot", None, Some(TOKEN)).await.1;
    assert_eq!(gone["removed"], json!(true), "{gone}");
    let refused = projects(removed).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "still signed in, but taken off the team");
    assert_eq!(refused.json()["code"], "forbidden");
    let stranger_jar = cookie(&stranger);
    let refused = send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, &stranger_jar)], None).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "signed in, so known, but a member of nothing");
    assert!(refused.json()["message"].as_str().unwrap().contains("weft members add monalisa"));
    let me = send(&app, Method::GET, "/v1/me", &[(header::COOKIE, &stranger_jar)], None).await;
    assert_eq!(me.status, StatusCode::FORBIDDEN, "the dashboard tells this apart from signed out");
    let made_up =
        send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, "weft_session=wbt_made_up")], None).await;
    assert_eq!(made_up.status, StatusCode::UNAUTHORIZED);
    assert!(made_up.json()["message"].as_str().unwrap().contains("sign in with GitHub"));

    let jar = cookie(&session);
    let elsewhere = send(
        &app,
        Method::POST,
        "/v1/auth/sign-out",
        &[(header::COOKIE, &jar), (header::ORIGIN, "https://evil.example")],
        None,
    )
    .await;
    assert_eq!(elsewhere.status, StatusCode::FORBIDDEN, "another site cannot sign a browser out");
    let out = send(
        &app,
        Method::POST,
        "/v1/auth/sign-out",
        &[(header::COOKIE, &jar), (header::ORIGIN, HERE)],
        None,
    )
    .await;
    assert_eq!(out.status, StatusCode::SEE_OTHER);
    assert_eq!(out.header(header::LOCATION), "/");
    assert!(out.header(header::SET_COOKIE).starts_with("weft_session=; Path=/; Max-Age=0"));
    let after = send(&app, Method::GET, "/v1/projects", &[(header::COOKIE, &jar)], None).await;
    assert_eq!(after.status, StatusCode::UNAUTHORIZED, "the old cookie no longer works anywhere");
}

#[tokio::test]
async fn a_bearer_token_wins_over_a_cookie_and_needs_no_origin() {
    let state = state();
    let stranger = signed_in(&state, "monalisa").await;
    let app = router(state);
    let bearer = format!("Bearer {TOKEN}");
    let jar = cookie(&stranger);
    let body = json!({"name": "shop", "repo": "acme/shop"});
    let made = send(
        &app,
        Method::POST,
        "/v1/projects",
        &[(header::AUTHORIZATION, &bearer), (header::COOKIE, &jar)],
        Some(body),
    )
    .await;
    assert_eq!(made.status, StatusCode::CREATED);
}

fn dashboard_files() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-dashboard-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("project")).unwrap();
    std::fs::create_dir_all(dir.join("_next/static/chunks")).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>Projects</h1>").unwrap();
    std::fs::write(dir.join("project/index.html"), "<h1>A project</h1>").unwrap();
    std::fs::write(dir.join("404.html"), "<h1>Not here</h1>").unwrap();
    std::fs::write(dir.join("_next/static/chunks/app-1a2b.js"), "console.log(1)").unwrap();
    std::fs::write(dir.parent().unwrap().join("weft-secret-beside"), "secret").unwrap();
    dir
}

#[tokio::test]
async fn serves_the_dashboards_files_and_nothing_outside_them() {
    let mut state = state();
    state.dashboard = Some(dashboard_files());
    let app = router(state);
    let home = send(&app, Method::GET, "/", &[], None).await;
    assert_eq!((home.status, home.body.as_slice()), (StatusCode::OK, b"<h1>Projects</h1>".as_slice()));
    assert_eq!(home.header(header::CONTENT_TYPE), "text/html; charset=utf-8");
    assert_eq!(home.header(header::CACHE_CONTROL), "no-cache");
    assert!(home.header(header::CONTENT_SECURITY_POLICY).ends_with("frame-ancestors 'none'"));
    let page = send(&app, Method::GET, "/project/?name=shop&tab=env", &[], None).await;
    assert_eq!(page.body, b"<h1>A project</h1>");
    let bare = send(&app, Method::GET, "/project?name=shop", &[], None).await;
    assert_eq!(
        (bare.status, bare.header(header::LOCATION)),
        (StatusCode::PERMANENT_REDIRECT, "/project/?name=shop".to_owned())
    );
    let asset = send(&app, Method::GET, "/_next/static/chunks/app-1a2b.js", &[], None).await;
    assert_eq!(asset.header(header::CACHE_CONTROL), "public, max-age=31536000, immutable");
    assert_eq!(asset.header(header::CONTENT_TYPE), "text/javascript; charset=utf-8");
    for outside in ["/../weft-secret-beside", "/%2e%2e/weft-secret-beside", "/.hidden", "/nowhere"] {
        let refused = send(&app, Method::GET, outside, &[], None).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{outside}");
        assert!(!String::from_utf8_lossy(&refused.body).contains("secret"), "{outside}");
    }
    let api = send(&app, Method::GET, "/v1/nowhere", &[], None).await;
    assert_eq!((api.status, api.json()["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
    let posted = send(&app, Method::POST, "/", &[], None).await;
    assert_eq!(posted.status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn says_how_to_turn_the_dashboard_on_when_it_is_not_installed() {
    let app = router(state());
    let home = send(&app, Method::GET, "/", &[], None).await;
    assert_eq!(home.status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&home.body).contains("WEFT_DASHBOARD_DIR"));
    assert_eq!(send(&app, Method::GET, "/project/", &[], None).await.status, StatusCode::NOT_FOUND);
}

/// A page's script holds the browser's session as long as it runs, so what a session may be answered is what a
/// script on the page may take away: never a project's variables whole (decision 0200).
#[tokio::test]
async fn a_browser_s_session_is_not_answered_a_project_s_variables() {
    let state = state();
    state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let jar = cookie(&signed_in(&state, "octocat").await);
    let app = router(state.clone());
    let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, HERE)];
    send(&app, Method::POST, "/v1/projects", &headers, Some(json!({"name": "shop", "repo": "acme/shop"})))
        .await;
    let set = json!({"value": "super-secret"});
    let set = send(&app, Method::PUT, "/v1/projects/shop/env/API_KEY", &headers, Some(set)).await;
    assert_eq!(set.status, StatusCode::OK, "{}", set.json());
    for environment in ["production", "preview"] {
        let path = format!("/v1/projects/shop/env/values/{environment}");
        let pulled = send(&app, Method::GET, &path, &headers, None).await;
        assert_eq!(pulled.status, StatusCode::FORBIDDEN, "{}", pulled.json());
        assert!(pulled.json()["message"].as_str().unwrap().contains("run `weft env pull`"));
        assert!(!pulled.json().to_string().contains("super-secret"));
        let person = weft_testkit::github_account(&GitHubLogin::parse("octocat").unwrap());
        let token = state.accounts().issue_token(&TeamId::first(), &person).await;
        let bearer = format!("Bearer {}", token.unwrap().token);
        let theirs = send(&app, Method::GET, &path, &[(header::AUTHORIZATION, &bearer)], None).await;
        assert_eq!(theirs.json()["values"]["API_KEY"], "super-secret", "the CLI's own token still pulls");
    }
}

/// Nor what outlives the page: a token goes on working once the browser is closed, and a command reads the variables it
/// runs with (decision 0042). Each is refused whatever it says, does nothing, and is in the activity log as refused.
#[tokio::test]
async fn a_browser_s_session_makes_no_token_and_runs_no_command() {
    let state = state();
    let (login, _) = state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let jar = cookie(&signed_in(&state, "octocat").await);
    let person = weft_testkit::github_account(&login);
    let own = state.accounts().issue_token(&TeamId::first(), &person).await.unwrap().token;
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let (_, live) = call(&app, Method::POST, "/v1/projects/shop/deployments", None, Some(TOKEN)).await;
    let (_, build) = agent(&app, "/v1/agent/claim", json!({"server": "srv_1"})).await;
    let built = format!("/v1/agent/jobs/{}/report", build["job"]["id"].as_str().unwrap());
    agent(&app, &built, json!({"server": "srv_1", "succeeded": true})).await;

    let (tokens, runs) = ("/v1/tokens", "/v1/projects/shop/runs");
    let asked = [
        (tokens, json!({"name": "claude", "project": "shop"})),
        (tokens, json!({"name": "claude", "project": "shop", "reach": "previews"})),
        (tokens, json!({"name": "claude", "project": "shop", "reach": "production"})),
        (runs, json!({"command": "env"})),
        (runs, json!({"command": "env", "deployment": live["id"]})),
    ];
    let (_, before) = call(&app, Method::GET, tokens, None, Some(TOKEN)).await;
    let headers = [(header::COOKIE, jar.as_str()), (header::ORIGIN, HERE)];
    for (path, body) in &asked {
        let refused = send(&app, Method::POST, path, &headers, Some(body.clone())).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{body}: {}", refused.json());
        let instead = if *path == tokens { "run `weft tokens create`" } else { "run `weft run`" };
        assert!(refused.json()["message"].as_str().unwrap().contains(instead), "{}", refused.json());
    }
    let (_, after) = call(&app, Method::GET, tokens, None, Some(TOKEN)).await;
    assert_eq!(after, before, "no token is made");
    let next = json!({"server": "srv_1", "runs": true});
    let (_, claimed) = agent(&app, "/v1/agent/claim", next.clone()).await;
    assert_eq!(claimed["job"], Value::Null, "no run is queued");
    let entries = state.activity.recent(&TeamId::first(), 50).await.unwrap();
    for refused in [format!("tokens.create {tokens} (refused)"), format!("runs.create {runs} (refused)")] {
        let entry = entries.iter().find(|entry| entry.what == refused);
        assert!(entry.is_some_and(|e| e.by == "octocat" && !e.done), "{refused}: {entries:?}");
    }

    for bearer in [own.as_str(), TOKEN] {
        for (path, body) in &asked {
            let (status, answer) = call(&app, Method::POST, path, Some(body.clone()), Some(bearer)).await;
            assert!(status.is_success(), "a token still may: {body}: {answer}");
        }
    }
    let (_, claimed) = agent(&app, "/v1/agent/claim", next).await;
    assert_eq!(claimed["job"]["work"]["kind"], "run", "{claimed}");
}

/// The attack: a page sends again, under the same idempotency key, what the member's own token asked for. The answer kept
/// under that key has the token in it (decision 0031), and the member's keys are theirs by token and browser alike.
#[tokio::test]
async fn a_browser_s_session_is_not_given_again_what_the_member_s_token_made() {
    let state = state();
    let (login, _) = state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let jar = cookie(&signed_in(&state, "octocat").await);
    let person = weft_testkit::github_account(&login);
    let own = state.accounts().issue_token(&TeamId::first(), &person).await.unwrap().token;
    let app = router(state.clone());
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    call(&app, Method::POST, "/v1/projects", Some(shop), Some(TOKEN)).await;
    let key = header::HeaderName::from_static(weft_contracts::IDEMPOTENCY_KEY_HEADER);
    let bearer = format!("Bearer {own}");
    let by_token = [(header::AUTHORIZATION, bearer.as_str()), (key.clone(), "token-1")];
    let by_page = [(header::COOKIE, jar.as_str()), (header::ORIGIN, HERE), (key, "token-1")];
    let asked = json!({"name": "claude", "project": "shop"});
    let made = send(&app, Method::POST, "/v1/tokens", &by_token, Some(asked.clone())).await;
    let token = made.json()["token"].as_str().unwrap().to_owned();
    for body in [asked.clone(), json!({"name": "another", "project": "shop"})] {
        let refused = send(&app, Method::POST, "/v1/tokens", &by_page, Some(body)).await;
        assert!(!String::from_utf8_lossy(&refused.body).contains(&token), "the token, given again");
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.json());
    }
    let entries = state.activity.recent(&TeamId::first(), 50).await.unwrap();
    assert!(entries.iter().any(|e| e.what == "tokens.create /v1/tokens (refused)"), "{entries:?}");
    let again = send(&app, Method::POST, "/v1/tokens", &by_token, Some(asked)).await;
    assert_eq!(again.json()["token"], token, "the CLI, sending it again, still is");
}
