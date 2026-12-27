//! Each project's firewall at the router (decision 0056): by the connection's address, or a trusted proxy's
//! forwarded one, never by what a visitor writes; with the server's own key let past, and never shown to an app.
//! And for a domain Cloudflare is in front of, Cloudflare alone, believed about the visitor (decision 0102).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::ManualClock;
use weft_testkit::TempDir;

use crate::state::tests::{once_another_has_read, waited_for, while_another_reads};
use crate::{RouterState, router};

const KEY: &str = "4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee4f1c0ffee12";

/// An app that answers with the address it was told and the key header, if it saw one.
async fn app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-");
        format!("for {} key {}", header("x-forwarded-for"), header(weft_contracts::LOCAL_KEY_HEADER))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A data directory with one app, `prj_1` on api.weft.test, with `firewall` if it is not null.
async fn data(firewall: Value) -> TempDir {
    let dir = TempDir::new("router-firewall");
    let mut routes = json!({"routes": [
        {"host": "api.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    if !firewall.is_null() {
        routes["firewalls"] = json!([firewall]);
    }
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "python3 server.py", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    let upstreams = json!({"upstreams": {"prj_1/rev_1": app().await}});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    std::fs::write(dir.path().join(weft_contracts::LOCAL_KEY_FILE), format!("{KEY}\n")).unwrap();
    dir
}

/// One request from a connection at `peer`, with `headers`; none when `peer` is `None`.
async fn send(
    state: &Arc<RouterState>,
    peer: Option<&str>,
    headers: &[(&str, &str)],
) -> (StatusCode, String) {
    let mut request = Request::builder().uri("/").header("host", "api.weft.test");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::empty()).unwrap();
    if let Some(peer) = peer {
        let peer = SocketAddr::new(peer.parse().unwrap(), 50_000);
        request.extensions_mut().insert(ConnectInfo(peer));
    }
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

fn block(range: &str) -> Value {
    json!({"project": "prj_1", "rules": [{"range": range, "action": "block"}]})
}

#[tokio::test]
async fn refuses_a_blocked_connection_whatever_it_says_it_is_for_and_tells_the_app_the_real_address() {
    let dir = data(block("203.0.113.0/24")).await;
    let state = Arc::new(RouterState::new(dir.path()));
    let (status, body) = send(&state, Some("203.0.113.7"), &[("x-forwarded-for", "198.51.100.4")]).await;
    assert_eq!(
        (status, body.trim()),
        (StatusCode::FORBIDDEN, "This site does not take requests from your address.")
    );
    let told = send(&state, Some("198.51.100.4"), &[("x-forwarded-for", "203.0.113.7")]).await;
    assert_eq!(
        told,
        (StatusCode::OK, "for 198.51.100.4 key -".to_owned()),
        "the visitor's own header is replaced"
    );
}

#[tokio::test]
async fn behind_a_trusted_proxy_the_visitor_is_the_rightmost_address_it_did_not_add_itself() {
    let dir = data(block("203.0.113.7")).await;
    let trusted = vec![weft_domain::IpNet::parse("10.0.0.0/8").unwrap()];
    let state = Arc::new(RouterState::new(dir.path()).with_trusted_proxies(trusted));
    let blocked = send(&state, Some("10.0.0.2"), &[("x-forwarded-for", "198.51.100.4, 203.0.113.7")]).await;
    assert_eq!(blocked.0, StatusCode::FORBIDDEN, "what the visitor wrote before the proxy's hop is not read");
    let through =
        send(&state, Some("10.0.0.2"), &[("x-forwarded-for", "203.0.113.7, 198.51.100.4, 10.0.0.9")]).await;
    assert_eq!(through, (StatusCode::OK, "for 198.51.100.4 key -".to_owned()));
    // A proxy's header from anyone else is the visitor's own, and not read.
    let untrusted = send(&state, Some("203.0.113.7"), &[("x-forwarded-for", "198.51.100.4")]).await;
    assert_eq!(untrusted.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_servers_own_key_passes_from_this_server_alone_and_no_app_ever_sees_it() {
    let allow_one = json!({"project": "prj_1", "rules": [{"range": "198.51.100.0/24", "action": "allow"}]});
    let dir = data(allow_one).await;
    let state = Arc::new(RouterState::new(dir.path()));
    let key = (weft_contracts::LOCAL_KEY_HEADER, KEY);
    assert_eq!(
        send(&state, Some("127.0.0.1"), &[key]).await,
        (StatusCode::OK, "for 127.0.0.1 key -".to_owned())
    );
    assert_eq!(send(&state, Some("::ffff:127.0.0.1"), &[key]).await.0, StatusCode::OK);
    assert_eq!(send(&state, Some("127.0.0.1"), &[]).await.0, StatusCode::FORBIDDEN, "this server, no key");
    let wrong = (weft_contracts::LOCAL_KEY_HEADER, "0".repeat(KEY.len()));
    assert_eq!(send(&state, Some("127.0.0.1"), &[(wrong.0, &wrong.1)]).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        send(&state, Some("203.0.113.7"), &[key]).await.0,
        StatusCode::FORBIDDEN,
        "the key from elsewhere"
    );
    // With no firewall at all, the key is still taken off.
    let open = data(Value::Null).await;
    let state = Arc::new(RouterState::new(open.path()));
    assert_eq!(
        send(&state, Some("203.0.113.7"), &[key]).await,
        (StatusCode::OK, "for 203.0.113.7 key -".to_owned())
    );
}

#[tokio::test]
async fn a_rule_it_cannot_read_or_a_visitor_it_cannot_place_is_refused() {
    let dir =
        data(json!({"project": "prj_1", "rules": [{"range": "203.0.113.7", "action": "quarantine"}]})).await;
    let state = Arc::new(RouterState::new(dir.path()));
    assert_eq!(send(&state, Some("198.51.100.4"), &[]).await.0, StatusCode::FORBIDDEN);
    let dir = data(block("203.0.113.7")).await;
    let state = Arc::new(RouterState::new(dir.path()));
    assert_eq!(send(&state, None, &[]).await.0, StatusCode::FORBIDDEN, "no connection, no address");
    let open = data(Value::Null).await;
    assert_eq!(send(&Arc::new(RouterState::new(open.path())), None, &[]).await.0, StatusCode::OK);
}

#[tokio::test]
async fn holds_each_address_to_its_rate_and_says_when_to_try_again() {
    let dir = data(json!({"project": "prj_1", "rate_limit": {"requests": 2, "per_seconds": 10}})).await;
    let clock = Arc::new(ManualClock::at(1_000_000));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    for _ in 0..2 {
        assert_eq!(send(&state, Some("203.0.113.7"), &[]).await.0, StatusCode::OK);
    }
    let request = Request::builder().uri("/").header("host", "api.weft.test").body(axum::body::Body::empty());
    let mut request = request.unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::new("203.0.113.7".parse().unwrap(), 50_000)));
    let refused = router(Arc::clone(&state)).oneshot(request).await.unwrap();
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.headers().get("retry-after").and_then(|v| v.to_str().ok()), Some("5"));
    assert_eq!(
        send(&state, Some("198.51.100.4"), &[]).await.0,
        StatusCode::OK,
        "another address has its own"
    );
    clock.advance(Duration::from_secs(5));
    assert_eq!(send(&state, Some("203.0.113.7"), &[]).await.0, StatusCode::OK);
}

#[tokio::test]
async fn the_servers_own_requests_reach_a_protected_production_and_no_one_elses_do() {
    // Its crons and background jobs are this server's own requests: a production behind sign-in still takes them.
    let dir = data(Value::Null).await;
    let mut routes: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("routes.json")).unwrap()).unwrap();
    routes["access"] = json!([{"project": "prj_1", "allowed": ["team-members"], "protect_production": true}]);
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    let state = Arc::new(RouterState::new(dir.path()));
    let key = (weft_contracts::LOCAL_KEY_HEADER, KEY);
    assert_eq!(
        send(&state, Some("127.0.0.1"), &[key]).await,
        (StatusCode::OK, "for 127.0.0.1 key -".to_owned())
    );
    assert_eq!(send(&state, Some("127.0.0.1"), &[]).await.0, StatusCode::UNAUTHORIZED, "this server, no key");
    let wrong = (weft_contracts::LOCAL_KEY_HEADER, "0".repeat(KEY.len()));
    assert_eq!(send(&state, Some("127.0.0.1"), &[(wrong.0, &wrong.1)]).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        send(&state, Some("203.0.113.7"), &[key]).await.0,
        StatusCode::UNAUTHORIZED,
        "the key from elsewhere"
    );
}

#[tokio::test]
async fn behind_cloudflare_only_cloudflare_reaches_the_domain_and_the_app_is_told_whom_it_names() {
    let dir = data(json!({"project": "prj_1", "cloudflare": ["api.weft.test"]})).await;
    let state = Arc::new(RouterState::new(dir.path()));
    let around = send(&state, Some("198.51.100.4"), &[("cf-connecting-ip", "198.51.100.4")]).await;
    assert_eq!(
        (around.0, around.1.trim()),
        (StatusCode::FORBIDDEN, "api.weft.test is served through Cloudflare."),
        "straight to the server, around Cloudflare"
    );
    let through = send(&state, Some("104.16.0.1"), &[("cf-connecting-ip", "198.51.100.4")]).await;
    assert_eq!(through, (StatusCode::OK, "for 198.51.100.4 key -".to_owned()));
    let unnamed = send(&state, Some("2606:4700::1"), &[]).await;
    assert_eq!(unnamed, (StatusCode::OK, "for 2606:4700::1 key -".to_owned()), "Cloudflare itself, then");
}

#[tokio::test]
async fn a_private_projects_name_answers_this_servers_own_requests_alone() {
    let dir = data(Value::Null).await;
    let path = dir.path().join("routes.json");
    let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    table["private"] = table["routes"].take();
    table["routes"] = json!([]);
    std::fs::write(&path, table.to_string()).unwrap();
    let state = Arc::new(RouterState::new(dir.path()));
    let key = (weft_contracts::LOCAL_KEY_HEADER, KEY);
    // Its crons and its jobs (decision 0167): from this server, with its key, which the app is never shown.
    let ours = send(&state, Some("127.0.0.1"), &[key]).await;
    assert_eq!(ours, (StatusCode::OK, "for 127.0.0.1 key -".to_owned()));
    let unknown = (StatusCode::NOT_FOUND, "No app is deployed at api.weft.test.\n".to_owned());
    assert_eq!(send(&state, Some("203.0.113.7"), &[]).await, unknown, "a visitor");
    assert_eq!(send(&state, Some("203.0.113.7"), &[key]).await, unknown, "the key from elsewhere");
    assert_eq!(send(&state, Some("127.0.0.1"), &[]).await, unknown, "this server, no key");
    let wrong = "0".repeat(KEY.len());
    assert_eq!(send(&state, Some("127.0.0.1"), &[(key.0, &wrong)]).await, unknown, "a wrong key");
    assert_eq!(send(&state, None, &[key]).await, unknown, "a connection whose address is unknown");
}

/// Puts `firewall` in the table in `dir`, as a change does.
fn change_to(dir: &TempDir, firewall: &Value) {
    let path = dir.path().join("routes.json");
    let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    table["firewalls"] = json!([firewall]);
    std::fs::write(&path, table.to_string()).unwrap();
}

/// An allow rule added, a block rule removed, a domain no longer behind Cloudflare, a rule this router can read again, and
/// a rate limit lifted (`specs/tla/TableLooks.tla`). Who is let in is the visitor by the change, not by the table before.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lets_in_an_address_that_a_change_another_caller_is_reading_lets_in() {
    let allow = |range: &str| json!({"range": range, "action": "allow"});
    let rules = |rules: Value| json!({"project": "prj_1", "rules": rules});
    let limit = json!({"project": "prj_1", "rate_limit": {"requests": 1, "per_seconds": 60}});
    let through =
        json!({"project": "prj_1", "rules": [allow("2606:4700::1")], "cloudflare": ["api.weft.test"]});
    let cases = [
        (rules(json!([allow("198.51.100.4")])), rules(json!([allow("198.51.100.4"), allow("2606:4700::1")]))),
        (block("2606:4700::1"), rules(json!([]))),
        (through, rules(json!([allow("2606:4700::1")]))),
        (rules(json!([{"range": "198.51.100.4", "action": "quarantine"}])), block("198.51.100.4")),
        (limit, rules(json!([]))),
    ];
    let mut turned_away = Vec::new();
    for (case, (before, change)) in cases.iter().enumerate() {
        let dir = data(before.clone()).await;
        let clock = Arc::new(ManualClock::at(1_000_000));
        let state = Arc::new(RouterState::new(dir.path()).with_clock(clock));
        // Cloudflare's own address, and a visitor it names that only the table before believes it about.
        let named = [("cf-connecting-ip", "203.0.113.7")];
        let asks = || waited_for(send(&state, Some("2606:4700::1"), &named));
        if case == 4 {
            assert_eq!(asks().0, StatusCode::OK);
            assert_eq!(asks().0, StatusCode::TOO_MANY_REQUESTS);
        } else {
            assert_eq!(asks().0, StatusCode::FORBIDDEN, "case {case}: by the table before");
        }
        change_to(&dir, change);
        let let_in = once_another_has_read(&state, asks);
        if let_in != (StatusCode::OK, "for 2606:4700::1 key -".to_owned()) {
            turned_away.push((case, let_in));
        }
    }
    assert_eq!(turned_away, []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_address_neither_table_lets_in_is_refused_and_one_the_table_before_lets_in_waits_for_no_change() {
    let limited = |rules: Value| json!({"project": "prj_1", "rules": rules, "rate_limit": {"requests": 2, "per_seconds": 60}});
    let blocked = json!({"range": "203.0.113.7", "action": "block"});
    let dir = data(limited(json!([blocked]))).await;
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::new(ManualClock::at(1_000_000))));
    let asks = |from: &'static str| {
        let state = Arc::clone(&state);
        move || waited_for(send(&state, Some(from), &[])).0
    };
    assert_eq!(asks("203.0.113.7")(), StatusCode::FORBIDDEN);
    let unchanged = while_another_reads(&state, asks("203.0.113.7"));
    assert_eq!(unchanged, Some(StatusCode::FORBIDDEN), "with no wait where the table has not changed");

    change_to(&dir, &limited(json!([blocked, {"range": "192.0.2.1", "action": "block"}])));
    assert_eq!(while_another_reads(&state, asks("198.51.100.4")), Some(StatusCode::OK));
    assert_eq!(once_another_has_read(&state, asks("203.0.113.7")), StatusCode::FORBIDDEN);

    // The refusals took nothing of its limit, and a request let in by the change takes one, not two.
    change_to(&dir, &limited(json!([])));
    assert_eq!(once_another_has_read(&state, asks("203.0.113.7")), StatusCode::OK);
    assert_eq!(asks("203.0.113.7")(), StatusCode::OK);
    assert_eq!(asks("203.0.113.7")(), StatusCode::TOO_MANY_REQUESTS);

    // A change that takes the project away takes its rules too, which lets nobody in.
    change_to(&dir, &block("203.0.113.7"));
    assert_eq!(asks("203.0.113.7")(), StatusCode::FORBIDDEN);
    std::fs::write(dir.path().join("routes.json"), json!({"routes": []}).to_string()).unwrap();
    assert_eq!(once_another_has_read(&state, asks("203.0.113.7")), StatusCode::FORBIDDEN);
}
