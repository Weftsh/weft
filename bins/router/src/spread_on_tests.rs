//! A production spread across two of its team's servers (decision 0178), as two real routers take part in it: the
//! home (srv_a) on 127.0.0.2 and a spread (srv_b) on 127.0.0.1, each listing the other's router key, each serving the
//! channel between them on the same port at its own address. Each attack a router could meet is tried as it would come.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::TestCa;
use weft_ports::Http01;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::crossing::tests::{HERE, THERE, key};
use crate::names::{CHALLENGE_SENT_ON, HOP_PROTO, HOP_VISITOR};
use crate::{Certificates, Forwarder, RouterState, router};

const HOST: &str = "shop.example.com";
const UPTIME: &str = weft_domain::UPTIME_USER_AGENT;

/// shop's app on `server`: it says which, who it was told asked, over what, and any hop header it was sent.
async fn app(server: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(move |request: Request| async move {
        let header =
            |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        let told = [header("x-forwarded-for"), header("x-forwarded-proto"), header(HOP_VISITOR)];
        format!("{server} {}", told.join(" "))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A server's data: shop's production route naming `servers` (id, address, the revisions it runs), any `more` routes,
/// the team's `routers` (id, address, key), and shop's app, answering as `runs` names it, when it runs here.
async fn shop_at(
    servers: &[(&str, IpAddr, &[&str])],
    more: &[Value],
    routers: &[(&str, IpAddr, &str)],
    runs: Option<&'static str>,
) -> TempDir {
    let dir = TempDir::new("router-spread-on");
    let servers: Vec<Value> = servers
        .iter()
        .map(|(id, address, runs)| json!({"id": id, "address": address, "runs": runs}))
        .collect();
    let route = json!({"host": HOST, "project": "prj_1", "revision": "rev_1", "environment": "production",
                       "servers": servers});
    let mut routes = vec![route];
    routes.extend(more.iter().cloned());
    let routers: Vec<Value> = routers
        .iter()
        .map(|(id, address, key)| json!({"id": id, "address": address, "router_key": key}))
        .collect();
    let table = json!({"routes": routes, "routers": routers});
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "python3 server.py", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [], "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}}, "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    if let Some(server) = runs {
        let upstreams = json!({"upstreams": {"prj_1/rev_1": app(server).await}, "generation": 1});
        std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    }
    dir
}

/// A router for `dir`, sending on to the team's routers on `port`, proving itself with the key in `keys`, and holding
/// a request that waits for a replica no longer than a test would.
fn router_for(dir: &TempDir, port: u16, keys: &TempDir) -> Arc<RouterState> {
    let forwarder = Forwarder::tls(1, port, rustls::RootCertStore::empty())
        .with_hop(crate::hop::HopKey::of(&key(keys).0).unwrap());
    let state = RouterState::new(dir.path()).with_forwarder(forwarder);
    Arc::new(state.with_wake_waits(Duration::from_millis(200), Duration::from_millis(200)))
}

/// `listener`, bound since its port was picked, for a router to serve on.
fn served(listener: std::net::TcpListener) -> tokio::net::TcpListener {
    listener.set_nonblocking(true).unwrap();
    tokio::net::TcpListener::from_std(listener).unwrap()
}

/// Serves HTTPS, and with it the channel between routers, for `state` on `listener`.
fn serve_on(listener: std::net::TcpListener, dir: &TempDir, state: Arc<RouterState>) {
    let listener = served(listener);
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    tokio::spawn(crate::https::serve(listener, state, certificates));
}

/// The two servers' routers, with their data and keys kept for the test's length.
struct Two {
    spread: Arc<RouterState>,
    home: Arc<RouterState>,
    _kept: [TempDir; 4],
}

/// The two servers: the spread here (srv_b) with `spread` as its route's servers, the home there (srv_a) with `home`
/// as its own and `home_more` beside it, and shop's app running where each of `runs` says.
async fn two(
    spread: &[(&str, IpAddr, &[&str])],
    home: &[(&str, IpAddr, &[&str])],
    home_more: &[Value],
    (spread_runs, home_runs): (Option<&'static str>, Option<&'static str>),
) -> Two {
    let (spread_keys, home_keys) = (TempDir::new("router-spread-keys"), TempDir::new("router-spread-keys"));
    let (spread_public, home_public) = (key(&spread_keys).1, key(&home_keys).1);
    let [there, here] = weft_testkit::listeners([THERE, HERE]);
    let port = here.local_addr().unwrap().port();
    let home_dir = shop_at(home, home_more, &[("srv_b", HERE, &spread_public)], home_runs).await;
    let home_router = router_for(&home_dir, port, &home_keys);
    serve_on(there, &home_dir, Arc::clone(&home_router));
    let spread_dir = shop_at(spread, &[], &[("srv_a", THERE, &home_public)], spread_runs).await;
    let spread_router = router_for(&spread_dir, port, &spread_keys);
    serve_on(here, &spread_dir, Arc::clone(&spread_router));
    Two { spread: spread_router, home: home_router, _kept: [spread_dir, home_dir, spread_keys, home_keys] }
}

/// A request for shop to `state`'s router from `from`, with `headers` as the one asking wrote them.
async fn visit(state: &Arc<RouterState>, from: SocketAddr, headers: &[(&str, &str)]) -> (StatusCode, String) {
    let mut request = Request::builder().uri("/").header("host", HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(from));
    let answered = router(Arc::clone(state)).oneshot(request);
    let response = Limit::of(Duration::from_secs(10)).wait_for(answered).await.expect("answered").unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

const VISITOR_AT: SocketAddr = SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::new(198, 51, 100, 7)), 50_000);

#[tokio::test]
async fn a_spread_with_no_replica_up_sends_its_visitor_on_to_the_home_as_who_they_are() {
    let servers =
        two(&[("srv_a", THERE, &["rev_1"])], &[("srv_b", HERE, &[])], &[], (None, Some("srv_a"))).await;
    let forged = [(HOP_VISITOR, "203.0.113.66"), (HOP_PROTO, "https"), ("x-forwarded-for", "203.0.113.66")];
    let (status, told) = visit(&servers.spread, VISITOR_AT, &forged).await;
    assert_eq!(
        (status, told.as_str()),
        (StatusCode::OK, "srv_a 198.51.100.7 http -"),
        "served by the home, told who connected over what, never what they wrote, and sent no hop header"
    );
}

#[tokio::test]
async fn a_spread_serves_its_own_visitors_once_a_replica_of_it_is_up() {
    let servers = two(
        &[("srv_a", THERE, &["rev_1"])],
        &[("srv_b", HERE, &["rev_1"])],
        &[],
        (Some("srv_b"), Some("srv_a")),
    )
    .await;
    let (status, told) = visit(&servers.spread, VISITOR_AT, &[]).await;
    assert_eq!((status, told.as_str()), (StatusCode::OK, "srv_b 198.51.100.7 http -"));
}

/// The home has moved on to srv_c, which the spread's table does not say yet: the old home forwards for shop and names
/// the spread still, so it sends the visitor on as who they are. One that names it no longer takes them for a call.
#[tokio::test]
async fn an_old_home_that_names_the_spread_sends_its_visitor_on_to_where_the_app_moved() {
    let next = IpAddr::from([127, 0, 0, 3]);
    for (named, expected) in [(true, StatusCode::OK), (false, StatusCode::NOT_FOUND)] {
        let keys = [(); 3].map(|()| TempDir::new("router-spread-keys"));
        let [spread, old, new] = [0, 1, 2].map(|n| key(&keys[n]).1);
        let [here, there, at_next] = weft_testkit::listeners([HERE, THERE, next]);
        let port = here.local_addr().unwrap().port();
        let new_dir = shop_at(&[], &[], &[("srv_a", THERE, &old)], Some("srv_c")).await;
        let names_spread: &[(&str, IpAddr, &[&str])] = if named { &[("srv_b", HERE, &[])] } else { &[] };
        let routers = [("srv_b", HERE, &*spread), ("srv_c", next, &*new)];
        let old_dir = shop_at(names_spread, &[], &routers, None).await;
        with(&new_dir, |table| table["forwarders"] = json!([THERE]));
        let moving = json!({"id": "mov_1", "part": "forwarding", "to": next});
        with(&old_dir, |table| table["routes"][0]["moving"] = moving);
        serve_on(at_next, &new_dir, router_for(&new_dir, port, &keys[2]));
        serve_on(there, &old_dir, router_for(&old_dir, port, &keys[1]));
        drop(here);
        let dir = shop_at(&[("srv_a", THERE, &["rev_1"])], &[], &[("srv_a", THERE, &old)], None).await;
        let (status, said) = visit(&router_for(&dir, port, &keys[0]), VISITOR_AT, &[]).await;
        assert_eq!(status, expected, "named: {named}: {said}");
        assert!(!named || said == "srv_c 198.51.100.7 http -", "{said}");
    }
}

/// Changes the table in `dir`.
fn with(dir: &TempDir, change: impl FnOnce(&mut Value)) {
    let path = dir.path().join("routes.json");
    let mut table = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    change(&mut table);
    std::fs::write(path, table.to_string()).unwrap();
}

#[tokio::test]
async fn sends_nothing_on_to_a_server_whose_agent_does_not_say_it_runs_the_routed_revision() {
    let servers =
        two(&[("srv_a", THERE, &["rev_0"])], &[("srv_b", HERE, &[])], &[], (None, Some("srv_a"))).await;
    let (status, told) = visit(&servers.spread, VISITOR_AT, &[("user-agent", UPTIME)]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "held here while its own replica starts: {told}");
    assert!(!told.contains("srv_a"), "{told}");
}

/// Both servers name the other as running shop's revision, and neither has a replica up: a request sent on is held
/// where it lands, never sent back, so it is answered at all.
#[tokio::test]
async fn never_sends_on_a_request_another_router_sent_it() {
    let servers =
        two(&[("srv_a", THERE, &["rev_1"])], &[("srv_b", HERE, &["rev_1"])], &[], (None, None)).await;
    let (status, told) = visit(&servers.spread, VISITOR_AT, &[("user-agent", UPTIME)]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{told}");
    let (status, _) = visit(&servers.home, VISITOR_AT, &[("user-agent", UPTIME)]).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "nor from the home's side");
}

/// The home's table names srv_b for another app alone: what srv_b sends on for shop names no visitor the home
/// believes, and is taken as srv_b's own call, which shop's name is not.
#[tokio::test]
async fn believes_a_visitor_sent_on_only_from_a_server_named_for_the_app_it_is_for() {
    let blog = json!({"host": "blog.example.com", "project": "prj_2", "revision": "rev_9", "environment": "production",
                      "servers": [{"id": "srv_b", "address": HERE}]});
    let servers = two(&[("srv_a", THERE, &["rev_1"])], &[], &[blog], (None, Some("srv_a"))).await;
    let (status, told) = visit(&servers.spread, VISITOR_AT, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{told}");
    assert!(told.contains(".internal") && !told.contains("srv_a"), "taken as a call, never served: {told}");
}

#[test]
fn a_request_this_server_asked_an_edge_server_passed_or_an_app_called_stays_where_it_is() {
    let request = || Request::builder().uri("/").body(Body::empty()).unwrap();
    assert!(!super::stays(&request()));
    let mut asked = request();
    asked.extensions_mut().insert(crate::firewall::ThisServer);
    assert!(super::stays(&asked), "a cron, a job or a smoke test is this server's own");
    let mut passed = request();
    passed.extensions_mut().insert(crate::edge::Passed);
    assert!(super::stays(&passed), "sent here over the channel, or passed here by an edge server");
}

/// A stand-in for the router of another of shop's servers on `listener`: its own answer to the authority's challenge
/// `theirs`, "No such challenge." to any other, and how many it was asked, and how many came marked as sent on.
fn other_router(listener: std::net::TcpListener) -> Arc<(AtomicUsize, AtomicUsize)> {
    let counts = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
    let listener = served(listener);
    let seen = Arc::clone(&counts);
    let answers = axum::Router::new().fallback(any(move |request: Request| {
        let seen = Arc::clone(&seen);
        async move {
            seen.0.fetch_add(1, Ordering::SeqCst);
            if request.headers().contains_key(CHALLENGE_SENT_ON) {
                seen.1.fetch_add(1, Ordering::SeqCst);
            }
            match request.uri().path() {
                "/.well-known/acme-challenge/theirs" => (StatusCode::OK, "theirs.thumbprint"),
                _ => (StatusCode::NOT_FOUND, "No such challenge."),
            }
        }
    }));
    tokio::spawn(async move { axum::serve(listener, answers).await.unwrap() });
    counts
}

/// shop's router here, with TLS on and shop's route naming srv_a there, plain HTTP to the team's routers on `port`.
async fn with_tls(port: u16) -> (Arc<RouterState>, TempDir) {
    let dir = shop_at(&[("srv_a", THERE, &[])], &[], &[], None).await;
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    certificates.put("ours", "ours.here");
    let state = RouterState::new(dir.path()).with_tls(certificates).with_forwarder(Forwarder::plain(port));
    (Arc::new(state), dir)
}

async fn challenge(state: &Arc<RouterState>, token: &str, marked: bool) -> (StatusCode, String) {
    let mut request =
        Request::builder().uri(format!("/.well-known/acme-challenge/{token}")).header("host", HOST);
    if marked {
        request = request.header(CHALLENGE_SENT_ON, "1");
    }
    let response = router(Arc::clone(state)).oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).trim_end().to_owned())
}

#[tokio::test]
async fn asks_the_apps_other_servers_for_a_challenge_it_cannot_answer_marked_so_none_sends_it_on_again() {
    let [there] = weft_testkit::listeners([THERE]);
    let port = there.local_addr().unwrap().port();
    let counts = other_router(there);
    let (here, _dir) = with_tls(port).await;
    assert_eq!(challenge(&here, "ours", false).await, (StatusCode::OK, "ours.here".to_owned()), "its own");
    assert_eq!(counts.0.load(Ordering::SeqCst), 0, "one it can answer, it answers alone");
    assert_eq!(challenge(&here, "theirs", false).await, (StatusCode::OK, "theirs.thumbprint".to_owned()));
    assert_eq!(challenge(&here, "nobodys", false).await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        (counts.0.load(Ordering::SeqCst), counts.1.load(Ordering::SeqCst)),
        (2, 2),
        "each sent on marked"
    );
    assert_eq!(
        challenge(&here, "theirs", true).await.0,
        StatusCode::NOT_FOUND,
        "one sent on goes no further"
    );
    assert_eq!(counts.0.load(Ordering::SeqCst), 2);
}
