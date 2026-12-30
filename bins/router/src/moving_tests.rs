//! A router's part in moving an app between servers (decision 0071): what it serves, holds and sends on, as each
//! route's part in the move says, against a second real router, the one the app moves to.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::TestCa;
use weft_contracts::RouterLoad;
use weft_ports::Http01;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::waits::OUTLASTS_A_HALT;
use crate::{Certificates, Forwarder, RouterState, router};

const HOST: &str = "shop.example.com";
const VISITOR: [u8; 4] = [198, 51, 100, 7];

/// shop's app on one server: it says which, what it was asked, and who it was told asked.
async fn app(server: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(move |request: Request| async move {
        let header =
            |name| request.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("-").to_owned();
        format!("{server} | {} | {} | {}", request.uri(), header("x-forwarded-for"), header("cookie"))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A server's data directory: shop's production built as an app, its route with this server's part in the move,
/// and where its app listens when it runs here.
fn server(moving: &Value, upstream: Option<&str>, forwarders: &[&str]) -> TempDir {
    let dir = TempDir::new("router-moving");
    part(&dir, moving, forwarders);
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    let spec = json!({
        "source": "Procfile", "build": {"output_directory": null, "env": {}},
        "services": [{"name": "web", "command": "python3 server.py", "kind": "Web"}],
        "redirects": [], "rewrites": [], "headers": [], "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}}, "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    if let Some(upstream) = upstream {
        listens(&dir, upstream);
    }
    dir
}

/// The agent writes the server's part in the move.
fn part(dir: &TempDir, moving: &Value, forwarders: &[&str]) {
    let route = json!({"host": HOST, "project": "prj_1", "revision": "rev_1", "environment": "production",
                       "moving": moving});
    let table = json!({"routes": [route], "forwarders": forwarders});
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
}

/// The agent writes where the app listens: it runs.
fn listens(dir: &TempDir, upstream: &str) {
    let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}, "generation": 1});
    std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
}

/// The router at `dir`, waiting up to `wait` as a wake does, reaching the one the app moved to with `forwarder`.
fn state(dir: &TempDir, forwarder: Forwarder, wait: Duration) -> Arc<RouterState> {
    Arc::new(RouterState::new(dir.path()).with_wake_waits(wait, wait).with_forwarder(forwarder))
}

/// A router listening for real, as the one the app moved to does: its port.
async fn listening(state: Arc<RouterState>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let service = router(state).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    port
}

/// A visitor's request to `state`'s router, from `VISITOR`, signed in to the preview.
fn visit(path: &str) -> Request {
    let mut request = Request::builder()
        .uri(path)
        .header("host", HOST)
        .header("cookie", "weft_preview=signed; theme=dark")
        .body(Body::empty())
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from((VISITOR, 50_000))));
    request
}

async fn send(state: &Arc<RouterState>, request: Request) -> (StatusCode, String) {
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

/// What a held request was answered once it could be. The router would hold it for longer than any halt lasts.
async fn let_go(held: tokio::task::JoinHandle<(StatusCode, String)>) -> (StatusCode, String) {
    Limit::of(Duration::from_secs(10)).wait_for(held).await.expect("still held").unwrap()
}

fn load(state: &RouterState, dir: &TempDir) -> RouterLoad {
    state.report_load(1_000).unwrap();
    serde_json::from_slice(&std::fs::read(dir.path().join("load.json")).unwrap()).unwrap()
}

fn routed(state: &RouterState, dir: &TempDir) -> Vec<String> {
    load(state, dir).routed.into_iter().collect()
}

/// A preview promoted to production is one revision on two hosts: with production still served here the router sends
/// to it, and says of the preview's move alone that it holds what comes.
#[tokio::test]
async fn says_which_moves_it_holds_requests_for_though_another_route_runs_the_same_revision_here() {
    let upstream = app("srv_1").await;
    let dir = server(&Value::Null, Some(&upstream), &[]);
    let here = state(&dir, Forwarder::plain(1), Duration::from_millis(300));
    assert!(load(&here, &dir).holding.is_empty(), "nothing leaves");
    let part = |moving: Value| {
        let route = |host: &str, environment: &str, moving: Value| {
            json!({"host": host, "project": "prj_1", "revision": "rev_1", "environment": environment,
                   "moving": moving})
        };
        let routes = [route(HOST, "production", Value::Null), route("idea.preview.test", "preview", moving)];
        std::fs::write(dir.path().join("routes.json"), json!({ "routes": routes }).to_string()).unwrap();
    };
    part(json!({"part": "leaving", "id": "mov_1"}));
    let said = load(&here, &dir);
    assert_eq!(said.holding.into_iter().collect::<Vec<_>>(), ["mov_1"]);
    assert_eq!(
        said.routed.into_iter().collect::<Vec<_>>(),
        ["prj_1/rev_1"],
        "production's visitors go to it"
    );
    assert_eq!(send(&here, visit("/")).await.0, StatusCode::OK, "production is answered here meanwhile");
    part(json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"}));
    assert!(load(&here, &dir).holding.is_empty(), "sent on: held no more");
}

/// The server an app leaves forwards its requests from the switch, a claim before this server's own table says the
/// app arrived: a request for an app on its way here is held, as during a wake, never told nothing is here.
#[tokio::test]
async fn holds_a_request_for_an_app_on_its_way_here_and_serves_it_once_the_app_has_arrived_and_is_up() {
    let upstream = app("srv_2").await;
    let dir = server(&json!({"part": "arriving", "id": "mov_1"}), None, &[]);
    let here = state(&dir, Forwarder::plain(1), OUTLASTS_A_HALT);
    let waiting = tokio::spawn({
        let here = Arc::clone(&here);
        async move { send(&here, visit("/cart")).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished(), "held while the app is on its way here");
    assert!(routed(&here, &dir).is_empty(), "nothing goes to it from here");
    part(&dir, &json!({"part": "arrived", "id": "mov_1"}), &[]);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!waiting.is_finished(), "held while the app starts, as during a wake");
    assert_eq!(routed(&here, &dir), ["prj_1/rev_1"], "it may send to it now");
    listens(&dir, &upstream);
    let (status, body) = let_go(waiting).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_2 | /cart | 198.51.100.7 | theme=dark"));
}

/// One whose move is cancelled while it waits goes nowhere: the app never came here, and runs where it was.
#[tokio::test]
async fn tells_a_request_for_an_app_that_never_arrives_to_try_again() {
    let dir = server(&json!({"part": "arriving", "id": "mov_1"}), None, &[]);
    let here = state(&dir, Forwarder::plain(1), Duration::from_millis(300));
    let response = router(Arc::clone(&here)).oneshot(visit("/")).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "2");
    let held = tokio::spawn({
        let here = Arc::clone(&here);
        async move { send(&here, visit("/")).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    std::fs::write(dir.path().join("routes.json"), json!({"routes": []}).to_string()).unwrap();
    let (status, body) = let_go(held).await;
    assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "No app is deployed at shop.example.com.\n"));
}

#[tokio::test]
async fn holds_a_leaving_apps_requests_then_sends_them_to_the_server_it_moved_to_naming_the_visitor() {
    let (leaving_app, target_app) = (app("srv_1").await, app("srv_2").await);
    let target_dir = server(&json!({"part": "arrived", "id": "mov_1"}), Some(&target_app), &["127.0.0.1"]);
    let target = listening(state(&target_dir, Forwarder::plain(1), OUTLASTS_A_HALT)).await;
    let dir = server(&json!({"part": "leaving", "id": "mov_1"}), Some(&leaving_app), &[]);
    let here = state(&dir, Forwarder::plain(target), OUTLASTS_A_HALT);
    assert!(routed(&here, &dir).is_empty(), "let go of, so the agent can stop it");
    let held = tokio::spawn({
        let here = Arc::clone(&here);
        async move { send(&here, visit("/cart?item=7")).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held.is_finished(), "neither served here nor sent on before the switch");
    part(&dir, &json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"}), &[]);
    let (status, body) = let_go(held).await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::OK, "srv_2 | /cart?item=7 | 198.51.100.7 | theme=dark"),
        "served on the target, which signs who opened it and is told who asked"
    );
    assert!(routed(&here, &dir).is_empty());
    // The target believes who asked only from a server forwarding to it.
    part(&target_dir, &json!({"part": "arrived", "id": "mov_1"}), &[]);
    let (_, body) = send(&here, visit("/")).await;
    assert_eq!(body, "srv_2 | / | 127.0.0.1 | theme=dark");
}

#[tokio::test]
async fn serves_here_again_a_request_held_for_a_move_that_was_cancelled() {
    let upstream = app("srv_1").await;
    let dir = server(&json!({"part": "leaving", "id": "mov_1"}), Some(&upstream), &[]);
    let here = state(&dir, Forwarder::plain(1), OUTLASTS_A_HALT);
    let held = tokio::spawn({
        let here = Arc::clone(&here);
        async move { send(&here, visit("/")).await }
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!held.is_finished());
    part(&dir, &Value::Null, &[]);
    let (status, body) = let_go(held).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_1 | / | 198.51.100.7 | theme=dark"));
}

#[tokio::test]
async fn tells_a_request_held_past_the_wait_to_try_again_and_shows_a_browser_a_page_that_does() {
    let dir = server(&json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"}), None, &[]);
    // Nothing listens on port 1: the server it moved to does not answer yet.
    let here = state(&dir, Forwarder::plain(1), Duration::from_millis(300));
    let response = router(Arc::clone(&here)).oneshot(visit("/")).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "2");
    let mut page = visit("/");
    page.headers_mut().insert("accept", "text/html".parse().unwrap());
    let (status, body) = send(&here, page).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.contains("Moving shop.example.com") && body.contains("http-equiv=\"refresh\""), "{body}");
}

#[tokio::test]
async fn passes_the_authoritys_challenges_on_to_the_server_an_app_moved_to() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap().port();
    // The router the app moved to: its own answers to the authority, and what it was sent of anything else.
    let answers = axum::Router::new()
        .route(
            "/.well-known/acme-challenge/{token}",
            axum::routing::get(|axum::extract::Path(token): axum::extract::Path<String>| async move {
                format!("{token}.thumbprint")
            }),
        )
        .fallback(any(|request: Request| async move { format!("{:?}", request.headers()["cookie"]) }));
    tokio::spawn(async move { axum::serve(listener, answers).await.unwrap() });
    let dir = server(&json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"}), None, &[]);
    let certificates = Arc::new(
        Certificates::load(dir.path().join("certs"), TestCa::new().unwrap())
            .with_dns(crate::tls::AlwaysResolves),
    );
    certificates.put("ours", "ours.here");
    let here = Arc::new(
        RouterState::new(dir.path())
            .with_tls(Arc::clone(&certificates))
            .with_forwarder(Forwarder::plain(target)),
    );
    let (status, body) = send(&here, visit("/.well-known/acme-challenge/theirs")).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "theirs.thumbprint"), "the target's own answer");
    let (_, body) = send(&here, visit("/.well-known/acme-challenge/ours")).await;
    assert_eq!(body, "ours.here", "one it can answer itself, it answers");
    let (_, body) = send(&here, visit("/account")).await;
    assert_eq!(
        body, "\"weft_preview=signed; theme=dark\"",
        "sent on whole: who may open it is the target's call"
    );
    here.issue_certificates().await;
    assert!(
        certificates.has(HOST),
        "it keeps its own certificate for a host that may still reach it by its address"
    );
}

/// The way to the server an app moved to is plain HTTP for a challenge, since the authority asks for it so: what goes
/// that way is the question, never what a signed-in visitor asking for the same path sends with it.
#[tokio::test]
async fn a_challenge_passed_on_in_the_clear_carries_nothing_of_whoever_asked() {
    let target = crate::told_app::telling().await;
    let port = target.parse::<SocketAddr>().unwrap().port();
    let dir = server(&json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"}), None, &[]);
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), TestCa::new().unwrap()));
    let here =
        Arc::new(RouterState::new(dir.path()).with_tls(certificates).with_forwarder(Forwarder::plain(port)));
    let mut request = visit("/.well-known/acme-challenge/theirs?token=secret");
    *request.method_mut() = axum::http::Method::POST;
    *request.body_mut() = Body::from("password=hunter2");
    for (name, value) in [("authorization", "Bearer secret"), ("x-weft-protection-bypass", "secret")] {
        request.headers_mut().insert(name, value.parse().unwrap());
    }
    request.extensions_mut().insert(crate::https::Secure);
    let (_, asked) = send(&here, request).await;
    assert!(asked.starts_with("GET /.well-known/acme-challenge/theirs HTTP/1.1\r\n"), "{asked}");
    assert_eq!(crate::told_app::values(&asked, "host"), [HOST]);
    for secret in ["cookie", "signed", "authorization", "secret", "password", "198.51.100.7"] {
        assert!(!asked.contains(secret), "{secret} went in the clear: {asked}");
    }
}

#[tokio::test]
async fn sends_requests_on_over_https_only_to_a_router_whose_certificate_is_for_the_apps_name() {
    let authority = Arc::new(TestCa::new().unwrap());
    let target_app = app("srv_2").await;
    let target_dir = server(&Value::Null, Some(&target_app), &["127.0.0.1"]);
    let certificates = Arc::new(
        Certificates::load(target_dir.path().join("certs"), Arc::clone(&authority))
            .with_dns(crate::tls::AlwaysResolves),
    );
    let target = Arc::new(RouterState::new(target_dir.path()).with_tls(Arc::clone(&certificates)));
    target.issue_certificates().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(crate::https::serve(listener, target, certificates));
    let forwarding = json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"});
    let roots = |pem: &str| {
        let mut roots = rustls::RootCertStore::empty();
        let certs = rustls::pki_types::pem::PemObject::pem_slice_iter(pem.as_bytes()).map(Result::unwrap);
        roots.add_parsable_certificates(certs.collect::<Vec<rustls::pki_types::CertificateDer<'static>>>());
        roots
    };
    let dir = server(&forwarding, None, &[]);
    let trusting = Forwarder::tls(1, port, roots(&authority.root_pem()));
    let here = state(&dir, trusting, OUTLASTS_A_HALT);
    let (status, body) = send(&here, visit("/")).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_2 | / | 198.51.100.7 | theme=dark"));
    let stranger = TestCa::new().unwrap();
    let doubting =
        state(&dir, Forwarder::tls(1, port, roots(&stranger.root_pem())), Duration::from_millis(300));
    let (status, _) = send(&doubting, visit("/")).await;
    assert_eq!(
        status,
        StatusCode::SERVICE_UNAVAILABLE,
        "a certificate it cannot check is a server it does not trust"
    );
}

/// A production that moved off this server may still reach it on a custom domain on its address (decision 0071):
/// its certificate is kept here, whatever build production runs now; an app arriving here is not reached here yet.
#[tokio::test]
async fn certifies_a_host_it_forwards_on_whatever_it_runs_now_and_none_arriving() {
    let dir = server(&Value::Null, None, &[]);
    let forwarded = json!({"host": HOST, "project": "prj_1", "revision": "rev_9", "environment": "production",
                           "moving": {"part": "forwarding", "id": "mov_1", "to": "127.0.0.2"}});
    let arriving = json!({"host": "blog.example.com", "project": "prj_1", "revision": "rev_1",
                          "environment": "production", "moving": {"part": "arriving", "id": "mov_2"}});
    let table = json!({"routes": [forwarded, arriving]});
    std::fs::write(dir.path().join("routes.json"), table.to_string()).unwrap();
    let authority = Arc::new(TestCa::new().unwrap());
    let certificates = Arc::new(
        Certificates::load(dir.path().join("certs"), Arc::clone(&authority))
            .with_dns(crate::tls::AlwaysResolves),
    );
    let here = Arc::new(RouterState::new(dir.path()).with_tls(Arc::clone(&certificates)));
    here.issue_certificates().await;
    assert_eq!(authority.issued(), [HOST], "rev_9's build is not here, and it need not be");
}
