//! An edge server's router (decision 0086) against a second real router, the one the app runs behind: what it passes
//! on, how the visitor's address gets there, and what it refuses. Visitors connect from 127.0.0.2, servers from
//! 127.0.0.1; a loopback address another server names is that server's own (`peers::named_by`), so a visitor a header
//! carries is one the test writes in it.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::http::StatusCode;
use axum::routing::any;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tower::ServiceExt;
use weft_adapter_fakes::TestCa;
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::{Certificates, Forwarder, RouterState, router};

pub(super) const HOST: &str = "shop.example.com";

/// shop's app on one server: it says which, what it was asked, and who it was told asked.
pub(super) async fn app(server: &'static str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let app = axum::Router::new().fallback(any(move |request: Request| async move {
        let forwarded = request.headers().get("x-forwarded-for").and_then(|v| v.to_str().ok());
        format!("{server} | {} | {}", request.uri(), forwarded.unwrap_or("-"))
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    address
}

/// A server's data directory with `table` as its routing table, and shop's production running at `upstream`.
pub(super) fn server(table: &Value, upstream: Option<&str>) -> TempDir {
    let dir = TempDir::new("router-edge");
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
    if let Some(upstream) = upstream {
        let upstreams = json!({"upstreams": {"prj_1/rev_1": upstream}, "generation": 1});
        std::fs::write(dir.path().join("upstreams.json"), upstreams.to_string()).unwrap();
    }
    dir
}

/// shop's route, on the server that runs it.
pub(super) fn shop() -> Value {
    json!({"host": HOST, "project": "prj_1", "revision": "rev_1", "environment": "production"})
}

/// The edge role of a server that passes shop on to 127.0.0.1.
pub(super) fn passes_shop() -> Value {
    json!({"address": "203.0.113.10", "passes": [{"host": HOST, "to": "127.0.0.1"}]})
}

/// A router serving HTTPS for real at `dir`, with certificates from `authority`, reaching the others with
/// `forwarder` (its port given, so a router can be told its own): its port.
pub(super) async fn https(
    dir: &TempDir,
    authority: &Arc<TestCa>,
    forwarder: impl FnOnce(u16) -> Forwarder,
) -> u16 {
    https_at(dir, authority, forwarder, SocketAddr::from(([127, 0, 0, 1], 0))).await
}

/// `https`, listening at `at`: a server of its own at another loopback address.
pub(super) async fn https_at(
    dir: &TempDir,
    authority: &Arc<TestCa>,
    forwarder: impl FnOnce(u16) -> Forwarder,
    at: SocketAddr,
) -> u16 {
    let certificates = Arc::new(
        Certificates::load(dir.path().join("certs"), Arc::clone(authority))
            .with_dns(crate::tls::AlwaysResolves),
    );
    let listener = tokio::net::TcpListener::bind(at).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state =
        RouterState::new(dir.path()).with_tls(Arc::clone(&certificates)).with_forwarder(forwarder(port));
    let state = Arc::new(state);
    state.issue_certificates().await;
    tokio::spawn(crate::https::serve(listener, state, certificates));
    port
}

/// Routers that take HTTPS on `port`, as every router of a team takes it on the same one.
pub(super) fn on(port: u16) -> Forwarder {
    Forwarder::tls(1, port, rustls::RootCertStore::empty())
}

/// `GET /` for shop over HTTPS on `stream`, trusting only `authority`, after `first` (a PROXY header).
pub(super) async fn get(mut stream: TcpStream, authority: &TestCa, first: &[u8]) -> Result<String, String> {
    stream.write_all(first).await.unwrap();
    let mut roots = rustls::RootCertStore::empty();
    let pem = authority.root_pem();
    let certs = rustls::pki_types::pem::PemObject::pem_slice_iter(pem.as_bytes()).map(Result::unwrap);
    roots.add_parsable_certificates(certs.collect::<Vec<rustls::pki_types::CertificateDer<'static>>>());
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let name = rustls::pki_types::ServerName::try_from(HOST.to_owned()).unwrap();
    let mut tls = connector.connect(name, stream).await.map_err(|e| e.to_string())?;
    tls.write_all(format!("GET / HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut answer = String::new();
    tls.read_to_string(&mut answer).await.map_err(|e| e.to_string())?;
    Ok(answer.rsplit("\r\n\r\n").next().unwrap_or_default().to_owned())
}

/// A connection to `port` from `from`, as a visitor at that address makes it.
pub(super) async fn from(from: [u8; 4], port: u16) -> TcpStream {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind(SocketAddr::from((from, 0))).unwrap();
    socket.connect(SocketAddr::from(([127, 0, 0, 1], port))).await.unwrap()
}

#[tokio::test]
async fn passes_a_connection_for_an_app_on_another_server_whole() {
    let authority = Arc::new(TestCa::new().unwrap());
    let upstream = app("srv_2").await;
    let target_dir = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), Some(&upstream));
    let target = https(&target_dir, &authority, |_| Forwarder::plain(1)).await;
    let edge_dir = server(&json!({"routes": [], "edge": passes_shop()}), None);
    let edge_authority = Arc::new(TestCa::new().unwrap());
    let edge = https(&edge_dir, &edge_authority, |_| on(target)).await;
    let answer = get(from([127, 0, 0, 2], edge).await, &authority, b"").await;
    let answer = answer.as_deref();
    assert_eq!(
        answer,
        Ok("srv_2 | / | 127.0.0.1"),
        "answered there, with its certificate, as from the edge server"
    );
    assert!(edge_authority.issued().is_empty(), "the edge server holds no certificate for it");
}

/// A server that has said no key opens a connection here like this for a call from an app on it, too: only for an app
/// that comes here can it be a visitor's request that server sends on. One that has left this server is not.
#[tokio::test]
async fn passes_a_connection_from_the_server_that_runs_the_app_back_to_it_where_the_app_does_not_come_here() {
    let authority = Arc::new(TestCa::new().unwrap());
    let upstream = app("srv_2").await;
    let target_dir = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), Some(&upstream));
    let target = https(&target_dir, &authority, |_| Forwarder::plain(1)).await;
    let mut left = shop();
    left["moving"] = json!({"part": "forwarding", "id": "mov_1", "to": "127.0.0.1"});
    let mut other = shop();
    other["host"] = json!("other.example.com");
    for routes in [json!([]), json!([other]), json!([left])] {
        let edge_dir = server(&json!({"routes": routes, "edge": passes_shop()}), None);
        let edge = https(&edge_dir, &Arc::new(TestCa::new().unwrap()), |_| on(target)).await;
        let answer = get(from([127, 0, 0, 1], edge).await, &authority, b"").await;
        assert_eq!(answer.as_deref(), Ok("srv_2 | / | 127.0.0.1"), "with {routes}");
    }
}

/// Once the app has started here, its route names its move no longer, and its visitors may not be led here yet.
#[tokio::test]
async fn answers_a_connection_from_the_server_it_leads_an_apps_visitors_to_where_the_app_has_started_here() {
    let upstream = app("srv_1").await;
    let table = json!({"routes": [shop()], "forwarders": ["127.0.0.1"], "edge": passes_shop()});
    let edge_dir = server(&table, Some(&upstream));
    let authority = Arc::new(TestCa::new().unwrap());
    // Passed on, it would reach nobody.
    let edge = https(&edge_dir, &authority, |_| on(1)).await;
    let answer = get(from([127, 0, 0, 1], edge).await, &authority, b"").await;
    assert_eq!(answer.as_deref(), Ok("srv_1 | / | 127.0.0.1"));
}

#[tokio::test]
async fn believes_a_proxy_header_only_from_the_teams_edge_servers() {
    let authority = Arc::new(TestCa::new().unwrap());
    let upstream = app("srv_2").await;
    let header =
        super::proxy_v2::header("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let trusting = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), Some(&upstream));
    let trusting = https(&trusting, &authority, |_| Forwarder::plain(1)).await;
    let answer = get(from([127, 0, 0, 1], trusting).await, &authority, &header).await;
    assert_eq!(
        answer.as_deref(),
        Ok("srv_2 | / | 198.51.100.7"),
        "from an edge server, the visitor it names"
    );
    let answer = get(from([127, 0, 0, 2], trusting).await, &authority, &header).await;
    assert!(answer.is_err(), "from anyone else, the connection is closed: {answer:?}");
    let doubting = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.3"]}), Some(&upstream));
    let doubting = https(&doubting, &authority, |_| Forwarder::plain(1)).await;
    let answer = get(from([127, 0, 0, 1], doubting).await, &authority, &header).await;
    assert!(answer.is_err(), "nor from a server that is not one of them: {answer:?}");
    let answer = get(from([127, 0, 0, 2], doubting).await, &authority, b"").await;
    assert_eq!(answer.as_deref(), Ok("srv_2 | / | 127.0.0.2"), "a visitor with no header is answered");
}

/// A server whose table is behind may name another as running an app it runs itself, and the other this one: a
/// connection passed here is answered here, never passed on again, so it cannot go round. This router passes shop
/// on to its own port, so a second pass would never end.
#[tokio::test]
async fn never_passes_on_a_connection_passed_to_it() {
    let authority = Arc::new(TestCa::new().unwrap());
    let upstream = app("srv_1").await;
    let table = json!({"routes": [shop()], "forwarders": ["127.0.0.1"], "edge": passes_shop()});
    let dir = server(&table, Some(&upstream));
    let port = https(&dir, &authority, on).await;
    let header =
        super::proxy_v2::header("198.51.100.7:50000".parse().unwrap(), "203.0.113.10:443".parse().unwrap());
    let limit = Limit::of(Duration::from_secs(10));
    let answer = limit.wait_for(async { get(from([127, 0, 0, 1], port).await, &authority, &header).await });
    let answer = answer.await.expect("the connection went round and round");
    assert_eq!(answer.as_deref(), Ok("srv_1 | / | 198.51.100.7"));
}

/// A visitor's plain request to `state`'s router, from `from`.
pub(super) async fn visit(state: &Arc<RouterState>, path: &str, from: [u8; 4]) -> (StatusCode, String) {
    let mut request = Request::builder().uri(path).header("host", HOST).body(Body::empty()).unwrap();
    request.extensions_mut().insert(ConnectInfo(SocketAddr::from((from, 50_000))));
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn sends_a_plain_request_for_an_app_on_another_server_on_with_who_sent_it_challenges_and_all() {
    let upstream = app("srv_2").await;
    let target_dir = server(&json!({"routes": [shop()], "forwarders": ["127.0.0.1"]}), Some(&upstream));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap().port();
    let service = router(Arc::new(RouterState::new(target_dir.path())))
        .into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    let edge_dir = server(&json!({"routes": [], "edge": passes_shop()}), None);
    let certificates = Arc::new(Certificates::load(edge_dir.path().join("certs"), TestCa::new().unwrap()));
    let edge = Arc::new(
        RouterState::new(edge_dir.path()).with_tls(certificates).with_forwarder(Forwarder::plain(target)),
    );
    let (status, body) = visit(&edge, "/cart", [198, 51, 100, 7]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "srv_2 | /cart | 198.51.100.7"));
    let (_, body) = visit(&edge, "/.well-known/acme-challenge/theirs", [198, 51, 100, 7]).await;
    assert_eq!(body, "srv_2 | /.well-known/acme-challenge/theirs | 198.51.100.7", "the authority's too");
    let table = json!({"routes": [], "forwarders": ["127.0.0.1"], "edge": passes_shop()});
    std::fs::write(edge_dir.path().join("routes.json"), table.to_string()).unwrap();
    let (status, _) = visit(&edge, "/cart", [127, 0, 0, 1]).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "a request an edge server sent here is not sent on again");
}

/// A slow client connects and says nothing, to hold the connection open.
#[tokio::test]
async fn closes_a_connection_that_says_nothing_once_its_moment_has_passed() {
    let dir = server(&json!({"routes": [shop()]}), None);
    let state = RouterState::new(dir.path());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let _client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
    let (stream, peer) = listener.accept().await.unwrap();
    let within = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let opened = Limit::of(Duration::from_secs(5))
        .wait_for(super::open_within(&state, stream, peer, within))
        .await
        .expect("the router gave the connection up");
    assert!(opened.is_none());
    // ast-grep-ignore: test-limit-counts-a-halt -- the router gives it `within` by the real clock.
    let given = started.elapsed() >= within;
    assert!(given, "{:?}", started.elapsed());
}
