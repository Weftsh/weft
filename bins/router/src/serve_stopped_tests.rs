//! A stopped app's visitors read that it is stopped, over HTTPS, on every name it has (#1837): the routing table lists
//! its hosts under `stopped`, and has no route for them.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::{HeaderMap, Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_domain::Timestamp;
use weft_ports::Http01;
use weft_testkit::TempDir;

use crate::crossing::tests::{HERE, THERE};
use crate::names::CHALLENGE_SENT_ON;
use crate::serve::tls_tests::{https_get, site, state};
use crate::state::tests::{once_another_has_read, waited_for};
use crate::tls::SwitchableDns;
use crate::{Certificates, Forwarder, RouterState, router};

const HOST: &str = "shop.example.com";
const DAY: Duration = Duration::from_secs(24 * 3600);
const BROWSER: &str = "text/html,application/xhtml+xml,*/*;q=0.8";
const LINE: &str = "This app is stopped by its team.\n";
const NOWHERE: &str = "No app is deployed at shop.example.com.\n";

fn route() -> Value {
    json!({"host": HOST, "project": "prj_1", "revision": "rev_1", "environment": "production"})
}

/// A table with `routes`, and shop stopped where `stopped`.
fn table(routes: &[Value], stopped: bool) -> Value {
    let of_shop = json!([{"project": "prj_1", "number": 1, "hosts": [HOST]}]);
    let stopped = if stopped { of_shop } else { json!([]) };
    json!({"addresses": ["95.217.0.50"], "routes": routes, "stopped": stopped})
}

fn write(dir: &TempDir, table: &Value) {
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
}

/// shop, built and once served here, and stopped since.
fn stopped() -> TempDir {
    let dir = site();
    write(&dir, &table(&[], true));
    dir
}

async fn ask(
    state: &Arc<RouterState>,
    method: Method,
    path: &str,
    accept: &str,
) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder().method(method).uri(path).header("host", HOST).header("accept", accept);
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([198, 51, 100, 7], 50_000))));
    let (head, body) = router(Arc::clone(state)).oneshot(request).await.unwrap().into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (head.status, head.headers, String::from_utf8_lossy(&body).into_owned())
}

/// What a program is told at `/`.
async fn told(state: &Arc<RouterState>) -> (StatusCode, String) {
    let (status, _, body) = ask(state, Method::GET, "/", "*/*").await;
    (status, body)
}

#[tokio::test]
async fn a_browser_gets_a_page_that_stays_and_a_program_one_line() {
    let dir = stopped();
    let state = Arc::new(RouterState::new(dir.path()));
    for accept in [BROWSER, "*/*"] {
        let (status, headers, body) = ask(&state, Method::GET, "/", accept).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert_eq!(headers["cache-control"], "no-store");
        assert!(!headers.contains_key("retry-after"), "nobody knows when it is back");
        if accept == BROWSER {
            assert!(body.contains("<title>This app is stopped</title>"), "{body}");
            assert!(body.contains("Its team stopped it. It is back once they start it again."), "{body}");
            assert!(!body.contains("http-equiv") && !body.contains("class=\"dot\""), "{body}");
            let policy = headers["content-security-policy"].to_str().unwrap();
            assert!(policy.starts_with("default-src 'none'"), "Weft's page runs nothing: {policy}");
        } else {
            assert_eq!(body, LINE);
        }
    }
}

/// Its build is still on the disk, with the redirect, file and image that answered these before.
#[tokio::test]
async fn every_path_and_method_gets_it_whatever_answered_before() {
    let dir = site();
    let kept = dir.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    let always = json!({"has": [], "missing": []});
    spec["redirects"] = json!([{"source": "/old", "destination": "/", "status": 308, "when": always}]);
    std::fs::write(kept, spec.to_string()).unwrap();
    let state = Arc::new(RouterState::new(dir.path()));
    let before = [("/old", StatusCode::PERMANENT_REDIRECT), ("/index.html", StatusCode::OK)];
    for (path, answered) in before {
        assert_eq!(ask(&state, Method::GET, path, "*/*").await.0, answered, "{path}, while it runs");
    }

    write(&dir, &table(&[], true));
    let paths = ["/", "/old", "/index.html", "/_vercel/image?url=%2Fa.png&w=64&q=75", "/none"];
    for path in paths.into_iter().chain([weft_contracts::WHOLE_LOG_PATH, weft_contracts::METRICS_PATH]) {
        for method in [Method::GET, Method::HEAD, Method::POST, Method::DELETE, Method::OPTIONS] {
            let (status, _, body) = ask(&state, method.clone(), path, "*/*").await;
            // An answer to HEAD has no body, whatever it would have been.
            let line = if method == Method::HEAD { "" } else { LINE };
            assert_eq!((status, &*body), (StatusCode::SERVICE_UNAVAILABLE, line), "{method} {path}");
            let (status, _, body) = ask(&state, method.clone(), path, BROWSER).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {path}");
            let page = method == Method::HEAD || body.contains("<h1>This app is stopped</h1>");
            assert!(page, "a form sent, too: {method} {path}: {body}");
        }
    }
}

#[tokio::test]
async fn a_route_goes_before_a_stop_and_a_host_in_neither_has_no_app() {
    let dir = site();
    let state = Arc::new(RouterState::new(dir.path()));
    write(&dir, &table(&[route()], true));
    assert_eq!(told(&state).await, (StatusCode::OK, "<h1>Shop</h1>".to_owned()));
    write(&dir, &table(&[], false));
    assert_eq!(told(&state).await, (StatusCode::NOT_FOUND, NOWHERE.to_owned()));
}

/// Another request is reading the change as this one looks (`specs/tla/TableLooks.tla`): the table before it would call
/// an app stopped that was started again, and one just stopped not deployed at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn says_it_by_the_newest_table() {
    let now = |state: &Arc<RouterState>| once_another_has_read(state, || waited_for(told(state)));
    let dir = stopped();
    let state = Arc::new(RouterState::new(dir.path()));
    assert_eq!(told(&state).await.1, LINE);
    write(&dir, &table(&[route()], false));
    assert_eq!(now(&state), (StatusCode::OK, "<h1>Shop</h1>".to_owned()), "started again");

    write(&dir, &table(&[], false));
    assert_eq!(told(&state).await.1, NOWHERE);
    write(&dir, &table(&[], true));
    assert_eq!(now(&state), (StatusCode::SERVICE_UNAVAILABLE, LINE.to_owned()), "stopped just now");
}

#[tokio::test]
async fn its_certificate_is_asked_for_served_and_renewed() {
    let dir = stopped();
    let (authority, clock) = (Arc::new(TestCa::new().unwrap()), Arc::new(ManualClock::at(0)));
    authority.valid_until(Timestamp::from_millis(0).plus(DAY * 31));
    let state = state(&dir, Arc::clone(&authority), &clock);
    state.issue_certificates().await;
    assert_eq!(authority.issued(), [HOST], "it had none");

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let certificates = Arc::clone(state.certificates.as_ref().unwrap());
    tokio::spawn(crate::https::serve(listener, Arc::clone(&state), certificates));
    let answer = https_get(address, HOST, &authority.root_pem()).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 503") && answer.ends_with(LINE), "{answer}");

    state.report_load(0).unwrap();
    let report: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("load.json")).unwrap()).unwrap();
    assert_eq!(report["tls"][0]["host"], HOST, "the control plane hears of it: {report}");

    clock.advance(DAY * 2);
    state.issue_certificates().await;
    assert_eq!(authority.issued(), [HOST, HOST], "renewed when it is due");
}

#[tokio::test]
async fn a_visitor_who_comes_by_an_edge_server_gets_it_from_the_apps_own() {
    let mut own = table(&[], true);
    own["forwarders"] = json!(["127.0.0.1"]);
    let home = stopped();
    write(&home, &own);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let service =
        router(Arc::new(RouterState::new(home.path()))).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });

    let edge = TempDir::new("router-stopped-edge");
    let passes = json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": "127.0.0.1"}]});
    write(&edge, &json!({"routes": [], "edge": passes}));
    let edge = Arc::new(RouterState::new(edge.path()).with_forwarder(Forwarder::plain(port)));
    let (status, headers, body) = ask(&edge, Method::GET, "/cart", BROWSER).await;
    assert_eq!(
        (status, &headers["cache-control"]),
        (StatusCode::SERVICE_UNAVAILABLE, &"no-store".parse().unwrap())
    );
    assert!(body.contains("<title>This app is stopped</title>"), "{body}");
}

#[tokio::test]
async fn no_request_to_it_is_counted() {
    let dir = site();
    let clock = Arc::new(ManualClock::at(0));
    let state = Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(&clock)));
    told(&state).await;
    let counted = |state: &RouterState| {
        state.meter.report(0).iter().map(|minute| minute.totals.requests).collect::<Vec<_>>()
    };
    assert_eq!(counted(&state), [1], "while it runs");
    write(&dir, &table(&[], true));
    for path in ["/", "/index.html"] {
        assert_eq!(ask(&state, Method::GET, path, BROWSER).await.0, StatusCode::SERVICE_UNAVAILABLE);
    }
    assert_eq!(counted(&state), [1], "neither as a visit nor as an error of the app's");
}

/// shop, stopped, on a server whose table says `keeps` of where its challenges go: nothing, where that is null.
fn keeping(keeps: &Value) -> TempDir {
    let dir = stopped();
    let mut table = table(&[], true);
    if !keeps.is_null() {
        let mut of_host = keeps.clone();
        of_host["hosts"] = json!([0]);
        table["stopped"][0]["challenges"] = json!([of_host]);
    }
    write(&dir, &table);
    dir
}

/// The routers of two of the team's servers, here and there, with shop stopped on both, and how many requests came to
/// each from the other. An authority waits for the answer to `theirs`, which the one there has.
struct Two {
    here: Arc<RouterState>,
    asked_here: Arc<AtomicUsize>,
    asked_there: Arc<AtomicUsize>,
    _kept: [TempDir; 2],
}

fn two(here: &Value, there: &Value) -> Two {
    let kept = [keeping(here), keeping(there)];
    let [at_here, at_there] = weft_testkit::listeners([HERE, THERE]);
    let port = at_here.local_addr().unwrap().port();
    let serve = |dir: &TempDir, listener: std::net::TcpListener, token: &str| {
        let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
        certificates.put(token, &format!("{token}.thumbprint"));
        let state = RouterState::new(dir.path()).with_tls(certificates);
        let state = Arc::new(state.with_forwarder(Forwarder::plain(port)));
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&asked);
        let service =
            router(Arc::clone(&state)).layer(axum::middleware::map_request(move |request: Request| {
                counted.fetch_add(1, Ordering::SeqCst);
                std::future::ready(request)
            }));
        listener.set_nonblocking(true).unwrap();
        let listener = tokio::net::TcpListener::from_std(listener).unwrap();
        let service = service.into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
        (state, asked)
    };
    let (here, asked_here) = serve(&kept[0], at_here, "ours");
    let (_, asked_there) = serve(&kept[1], at_there, "theirs");
    Two { here, asked_here, asked_there, _kept: kept }
}

/// What the authority is told of `token` by the router of `state`; or another router, which `marked` it as sent on.
async fn challenge(state: &Arc<RouterState>, token: &str, marked: bool) -> (StatusCode, String) {
    let request = Request::builder().uri(format!("/.well-known/acme-challenge/{token}")).header("host", HOST);
    let request = if marked { request.header(CHALLENGE_SENT_ON, "1") } else { request };
    let mut request = request.body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from(([198, 51, 100, 7], 50_000))));
    let (head, body) = router(Arc::clone(state)).oneshot(request).await.unwrap().into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (head.status, String::from_utf8_lossy(&body).trim_end().to_owned())
}

/// A moved app's names stay as they are, so an authority may ask the server it left. A spread's stay until the spread
/// has ended and left, and until then it may ask any server of it.
#[tokio::test]
async fn a_challenge_gets_the_answer_of_the_server_that_asked_for_the_certificate() {
    let none = (StatusCode::NOT_FOUND, "No such challenge.".to_owned());
    let spread = (json!({"servers": [THERE]}), json!({"servers": [HERE]}));
    let moved = (
        json!({"moving": {"part": "forwarding", "id": "mov_1", "to": THERE}}),
        json!({"moving": {"part": "arrived", "id": "mov_1"}}),
    );
    for (here, there) in [spread, moved] {
        let two = two(&here, &there);
        let asked = || (two.asked_there.load(Ordering::SeqCst), two.asked_here.load(Ordering::SeqCst));
        let ours = (StatusCode::OK, "ours.thumbprint".to_owned());
        assert_eq!(challenge(&two.here, "ours", false).await, ours, "its own");
        assert_eq!(challenge(&two.here, "theirs", true).await, none, "one sent on goes no further: {here}");
        assert_eq!(ask(&two.here, Method::GET, "/cart", "*/*").await.2, LINE);
        assert_eq!(asked(), (0, 0), "nothing else is sent anywhere: {here}");

        let theirs = (StatusCode::OK, "theirs.thumbprint".to_owned());
        assert_eq!(challenge(&two.here, "theirs", false).await, theirs, "{here}");
        assert_eq!(challenge(&two.here, "nobodys", false).await, none, "{here}");
        assert_eq!(asked(), (2, 0), "each once, and never back: {here}");
    }
    let alone = two(&Value::Null, &Value::Null);
    assert_eq!(challenge(&alone.here, "theirs", false).await, none, "with nowhere to pass it to");
    assert_eq!(alone.asked_there.load(Ordering::SeqCst), 0);
}

/// Its names lead to another server alone: worth an order only where that one passes the challenge on to here.
#[tokio::test]
async fn its_certificate_is_asked_for_where_that_of_a_running_app_is() {
    let other = IpAddr::from([95, 217, 0, 51]);
    let cases = [
        (json!({"servers": [other]}), 1),
        (json!({"moving": {"part": "arrived", "id": "mov_1"}}), 1),
        (json!({"moving": {"part": "forwarding", "id": "mov_1", "to": other}}), 0),
        (Value::Null, 0),
    ];
    for (keeps, orders) in cases {
        let mut runs = route();
        if let Some(moving) = keeps.get("moving") {
            runs["moving"] = moving.clone();
        }
        if keeps.get("servers").is_some() {
            runs["servers"] = json!([{"id": "srv_b", "address": other}]);
        }
        let running = site();
        write(&running, &table(&[runs], false));
        for (dir, how) in [(running, "running"), (keeping(&keeps), "stopped")] {
            let path = dir.path().join("routes.json");
            let mut table: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            if keeps["moving"]["part"] == "arrived" {
                table["forwarders"] = json!([other]);
            }
            write(&dir, &table);
            let authority = Arc::new(TestCa::new().unwrap());
            let certificates = Certificates::load(dir.path().join("certs"), Arc::clone(&authority));
            let certificates = certificates.with_dns(SwitchableDns::pointing_at(&[other]));
            let state = RouterState::new(dir.path()).with_tls(Arc::new(certificates));
            state.issue_certificates().await;
            assert_eq!(authority.issued().len(), orders, "{how}: {keeps}");
        }
    }
}
