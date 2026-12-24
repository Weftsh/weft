//! Calls between apps on two of a team's servers (decision 0167): two routers, on 127.0.0.1 and 127.0.0.2, each with
//! its own key, the call sent over the channel between them, and each forgery the channel must refuse tried as the
//! router or the visitor that would make it.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_crypto::{Ed25519Check, IdentityKey, RouterKey};
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_contracts::{CALLER_HEADER, CallerClaims, Calls, IDENTITY_KEY_FILE, ROUTER_KEY_FILE};
use weft_ports::{SignatureCheck, Signer};
use weft_testkit::TempDir;

use super::runs_on;
use crate::calls::Caller;
use crate::calls::tests::NOW;
use crate::hop::HopKey;
use crate::names::HOP_CALLER;
use crate::{Certificates, Forwarder, RouterState, router};

pub(crate) const WEB: &str = "web.weft.test";
pub(crate) const API: &str = "api.weft.test";
pub(crate) const HERE: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
pub(crate) const THERE: IpAddr = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));

/// An app that answers with the host it was asked at, who the server said called, any hop header it was sent, and who
/// the router said asked.
async fn app() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(|request: Request| async move {
        let header =
            |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        format!(
            "{} {} {} {}",
            header("host"),
            header(CALLER_HEADER),
            header(HOP_CALLER),
            header("x-forwarded-for")
        )
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

fn app_entry(project: &str, name: &str, revision: &str, server: &str, host: &str) -> Value {
    json!({"project": project, "name": name, "revision": revision, "environment": "production",
           "server": server, "host": host})
}

/// acme's calls, as a server's table lists them: web and api share the network `shop`, web runs on `web_on` and api
/// on `api_on`, and the servers' routers are known by `servers` (id, address, key).
pub(crate) fn calls(web_on: &str, api_on: &str, servers: &[(&str, IpAddr, &str)]) -> Value {
    let servers: Vec<Value> = servers
        .iter()
        .map(|(id, address, key)| json!({"id": id, "address": address, "router_key": key}))
        .collect();
    json!({
        "team": "team_acme",
        "projects": [{"id": "prj_web", "name": "web"}, {"id": "prj_api", "name": "api"}],
        "networks": [{"name": "shop", "projects": ["prj_api", "prj_web"], "previews_reach_production": false}],
        "apps": [app_entry("prj_web", "web", "rev_web_1", web_on, WEB),
                 app_entry("prj_api", "api", "rev_api_1", api_on, API)],
        "servers": servers
    })
}

/// A server's data: its routes, `calls`, and api's app answering where it runs here.
pub(crate) async fn server(
    public: &[(&str, &str, &str)],
    private: &[(&str, &str, &str)],
    calls: &Value,
) -> TempDir {
    let dir = TempDir::new("router-crossing");
    let route = |(host, project, revision): &(&str, &str, &str)| json!({"host": host, "project": project, "revision": revision, "environment": "production"});
    let table = json!({"routes": public.iter().map(route).collect::<Vec<_>>(),
                       "private": private.iter().map(route).collect::<Vec<_>>(), "calls": calls});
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
    for (_, project, revision) in public.iter().chain(private) {
        std::fs::create_dir_all(dir.path().join(format!("builds/{project}/{revision}"))).unwrap();
        std::fs::write(dir.path().join(format!("builds/{project}/{revision}.deploy.json")), spec.to_string())
            .unwrap();
        upstreams.insert(format!("{project}/{revision}"), app().await.into());
    }
    std::fs::write(dir.path().join("upstreams.json"), json!({"upstreams": upstreams}).to_string()).unwrap();
    dir
}

/// The key a server's router proves itself with, made in its data directory, and how the table writes it.
pub(crate) fn key(dir: &TempDir) -> (RouterKey, String) {
    let key = RouterKey::kept_at(&dir.path().join(ROUTER_KEY_FILE)).unwrap();
    let public = key.public_key();
    (key, public)
}

/// A router for `dir`, reaching the others on `port` and proving itself with `key`.
pub(crate) fn router_at(dir: &TempDir, port: u16, key: Option<&RouterKey>) -> Arc<RouterState> {
    let mut forwarder = Forwarder::tls(1, port, rustls::RootCertStore::empty());
    if let Some(key) = key {
        forwarder = forwarder.with_hop(HopKey::of(key).unwrap());
    }
    Arc::new(RouterState::new(dir.path()).with_clock(ManualClock::at(NOW)).with_forwarder(forwarder))
}

/// Serves HTTPS for `state` on 127.0.0.2, on a port of its own, which it returns.
pub(crate) async fn serve_there(dir: &TempDir, state: Arc<RouterState>) -> u16 {
    let listener = tokio::net::TcpListener::bind((THERE, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    tokio::spawn(crate::https::serve(listener, state, certificates));
    port
}

/// What a call web's production makes to `http://api.internal/orders` answered, made through `state`.
pub(crate) async fn called(state: &Arc<RouterState>, headers: &[(&str, &str)]) -> (StatusCode, String) {
    let mut request = Request::builder().uri("/orders").header("host", "api.internal");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(axum::body::Body::empty()).unwrap();
    request.extensions_mut().insert(Caller { revision: "rev_web_1".to_owned(), from: None });
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, body.trim_end().to_owned())
}

/// Two servers: web on srv_a (here), api on srv_b (there), each router listing both keys unless `there_lists` says
/// otherwise. Returns here's router and there's data.
async fn two(there_lists: Option<&str>) -> (Arc<RouterState>, TempDir, TempDir) {
    let (here_dir, there_dir) = (TempDir::new("router-crossing-keys"), TempDir::new("router-crossing-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let listed =
        |here: &str| calls("srv_a", "srv_b", &[("srv_a", HERE, here), ("srv_b", THERE, &there_public)]);
    let there =
        server(&[], &[(API, "prj_api", "rev_api_1")], &listed(there_lists.unwrap_or(&here_public))).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let here = server(&[(WEB, "prj_web", "rev_web_1")], &[], &listed(&here_public)).await;
    (router_at(&here, port, Some(&here_key)), here, there)
}

#[tokio::test]
async fn a_call_reaches_an_app_on_another_of_the_teams_servers_signed_by_the_server_that_runs_it() {
    let (here, _here_dir, there) = two(None).await;
    let (status, told) = called(&here, &[(HOP_CALLER, "rev_api_1"), (CALLER_HEADER, "forged")]).await;
    assert_eq!(status, StatusCode::OK, "{told}");
    let [host, token, hop, from] = told.split(' ').collect::<Vec<_>>()[..] else { panic!("{told}") };
    assert_eq!(
        (host, hop, from),
        (API, "-", "127.0.0.1"),
        "asked at its own host, from the server that called"
    );
    let key = IdentityKey::kept_at(&there.path().join(IDENTITY_KEY_FILE)).unwrap();
    let (_, claims) = CallerClaims::decode(token, |signed, signature| {
        Ed25519Check.verify(&key.public_key(), signed, signature)
    })
    .unwrap_or_else(|| panic!("the key of the server api runs on does not check {token}"));
    assert!(claims.holds(API, NOW), "{claims:?}");
    assert_eq!((claims.project.as_str(), claims.environment.as_str()), ("web", "production"));
}

#[tokio::test]
async fn refuses_a_router_whose_key_the_other_servers_table_does_not_list() {
    let stranger = TempDir::new("router-crossing-stranger");
    let (_, stranger_public) = key(&stranger);
    let (here, _here_dir, _there) = two(Some(&stranger_public)).await;
    // TLS 1.3 tells a client its certificate was refused only once it sends: the call goes no further.
    let (status, told) = called(&here, &[]).await;
    assert_eq!(
        (status, told.as_str()),
        (StatusCode::BAD_GATEWAY, "The server this app runs on did not take the call: try again.")
    );
}

#[tokio::test]
async fn refuses_a_call_naming_an_app_the_server_that_sent_it_does_not_run() {
    let (here_dir, there_dir) = (TempDir::new("router-crossing-keys"), TempDir::new("router-crossing-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
    // There, web runs on srv_c: srv_a's router names an app its own server does not run.
    let there = server(&[], &[(API, "prj_api", "rev_api_1")], &calls("srv_c", "srv_b", &servers)).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let here = server(&[(WEB, "prj_web", "rev_web_1")], &[], &calls("srv_a", "srv_b", &servers)).await;
    let (status, told) = called(&router_at(&here, port, Some(&here_key)), &[]).await;
    assert_eq!(
        (status, told.as_str()),
        (StatusCode::FORBIDDEN, "The server that sent this call does not run the app it names.")
    );
}

/// What web's production is answered when it calls api from srv_a, where api runs on srv_b, whose table says web's home
/// is `home` and that it may call from `also_on` too.
async fn called_from_beside(home: &str, also_on: &[&str]) -> (StatusCode, String) {
    let (here_dir, there_dir) = (TempDir::new("router-crossing-keys"), TempDir::new("router-crossing-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
    let mut listed = calls(home, "srv_b", &servers);
    listed["apps"][0]["also_on"] = json!(also_on);
    let there = server(&[], &[(API, "prj_api", "rev_api_1")], &listed).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let here = server(&[(WEB, "prj_web", "rev_web_1")], &[], &calls("srv_a", "srv_b", &servers)).await;
    called(&router_at(&here, port, Some(&here_key)), &[]).await
}

/// A spread, a move's new server by a table from before the switch, and its old one by a table from after it, each stand
/// beside the home the table names (`specs/tla/SpreadCallers.tla`).
#[tokio::test]
async fn a_call_from_a_server_the_app_runs_on_beside_its_home_is_answered_as_from_its_home() {
    let (status, told) = called_from_beside("srv_c", &["srv_a", "srv_d"]).await;
    assert_eq!((status, told.split(' ').next()), (StatusCode::OK, Some(API)), "{told}");
    let (status, told) = called_from_beside("srv_c", &["srv_d"]).await;
    assert_eq!(
        (status, told.as_str()),
        (StatusCode::FORBIDDEN, "The server that sent this call does not run the app it names."),
        "srv_a runs no copy of it"
    );
}

#[tokio::test]
async fn a_call_that_crossed_once_crosses_no_further() {
    let (here_dir, there_dir) = (TempDir::new("router-crossing-keys"), TempDir::new("router-crossing-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
    // There, api has moved on to srv_c, and there's router serves it no more.
    let there = server(&[], &[], &calls("srv_a", "srv_c", &servers)).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    let here = server(&[(WEB, "prj_web", "rev_web_1")], &[], &calls("srv_a", "srv_b", &servers)).await;
    let (status, told) = called(&router_at(&here, port, Some(&here_key)), &[]).await;
    assert_eq!(
        (status, told.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "api does not run on this server, and a call crosses between servers once."
        )
    );
}

/// `dir`'s route for `host` as the server an app moved off holds it while the move's window lasts: forwarding to `to`.
fn forwarding(dir: &TempDir, host: &str, to: IpAddr) {
    let path = dir.path().join("routes.json");
    let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for route in table["private"].as_array_mut().unwrap().iter_mut().filter(|route| route["host"] == host) {
        route["moving"] = json!({"part": "forwarding", "id": "mov_1", "to": to});
    }
    std::fs::write(&path, table.to_string()).unwrap();
}

#[tokio::test]
async fn a_call_to_an_app_that_moved_off_this_server_reaches_it_where_it_moved() {
    let (here_dir, there_dir) = (TempDir::new("router-crossing-keys"), TempDir::new("router-crossing-keys"));
    let ((here_key, here_public), (there_key, there_public)) = (key(&here_dir), key(&there_dir));
    let servers = [("srv_a", HERE, here_public.as_str()), ("srv_b", THERE, there_public.as_str())];
    let there = server(&[], &[(API, "prj_api", "rev_api_1")], &calls("srv_a", "srv_b", &servers)).await;
    let port = serve_there(&there, router_at(&there, 1, Some(&there_key))).await;
    // api ran here, and moved to srv_b: for ten minutes this server still holds its route, forwarding it there.
    let public = [(WEB, "prj_web", "rev_web_1")];
    let here = server(&public, &[(API, "prj_api", "rev_api_1")], &calls("srv_a", "srv_b", &servers)).await;
    forwarding(&here, API, THERE);
    let (status, told) = called(&router_at(&here, port, Some(&here_key)), &[]).await;
    assert_eq!(status, StatusCode::OK, "{told}");
    assert_eq!(told.split(' ').nth(3), Some("127.0.0.1"), "answered by api where it runs now: {told}");
}

#[tokio::test]
async fn a_router_with_no_key_of_its_own_says_the_call_cannot_cross() {
    let (_, here_dir, _there) = two(None).await;
    let (status, told) = called(&router_at(&here_dir, 1, None), &[]).await;
    assert_eq!(
        (status, told.as_str()),
        (
            StatusCode::SERVICE_UNAVAILABLE,
            "api runs on another of the team's servers, which cannot be reached right now."
        )
    );
}

#[tokio::test]
async fn a_visitor_naming_a_caller_is_still_a_visitor_and_the_app_is_never_sent_the_name() {
    let (here, _here_dir, _there) = two(None).await;
    let request = |host: &str| {
        Request::builder()
            .uri("/")
            .header("host", host)
            .header(HOP_CALLER, "rev_web_1")
            .body(axum::body::Body::empty())
    };
    let response = router(Arc::clone(&here)).oneshot(request("api.internal").unwrap()).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND, "a visitor reaches no app by its .internal name");
    let response = router(Arc::clone(&here)).oneshot(request(WEB).unwrap()).await.unwrap();
    let told = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    assert_eq!(told.split(' ').nth(2), Some("-"), "the app is not sent the header: {told}");
}

#[test]
fn believes_a_call_only_from_the_server_that_runs_the_app_it_names() {
    let calls: Calls = serde_json::from_value(calls("srv_a", "srv_b", &[])).unwrap();
    assert!(runs_on(&calls, "rev_web_1", "srv_a"));
    assert!(!runs_on(&calls, "rev_web_1", "srv_b"), "another of the team's servers");
    assert!(!runs_on(&calls, "rev_gone", "srv_a"), "a revision the table does not list");
}

#[test]
fn believes_a_spreads_server_of_the_production_it_runs_and_of_no_other_app() {
    let mut listed = calls("srv_a", "srv_b", &[]);
    listed["apps"][0]["also_on"] = json!(["srv_c"]);
    let mut preview = app_entry("prj_web", "web", "rev_web_2", "srv_d", "cart--web.weft.test");
    preview["environment"] = "preview".into();
    preview["branch"] = "cart".into();
    listed["apps"].as_array_mut().unwrap().push(preview);
    let calls: Calls = serde_json::from_value(listed).unwrap();
    assert!(runs_on(&calls, "rev_web_1", "srv_c") && runs_on(&calls, "rev_web_1", "srv_a"));
    assert!(!runs_on(&calls, "rev_web_2", "srv_c"), "a preview of the same project");
    assert!(!runs_on(&calls, "rev_api_1", "srv_c"), "another project's app");
}
