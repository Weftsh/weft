//! HTTPS with certificates issued on the server (decision 0018), against the test authority, with a real
//! TLS handshake by a client that trusts only that authority's root.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use http_body_util::BodyExt;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_domain::Timestamp;
use weft_ports::{CertError, CertificateAuthority, Dns01, Http01, IssuedCertificate};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::{Certificates, RouterState, router};

const DAY: Duration = Duration::from_secs(24 * 3600);

/// A static site for `shop.example.com`, and a host no public authority would issue for.
pub(crate) fn site() -> TempDir {
    let dir = TempDir::new("router-tls");
    let routes = json!({"addresses": ["95.217.0.50"], "routes": [
        {"host": "shop.example.com", "project": "prj_1", "revision": "rev_1", "environment": "production"},
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_1/rev_1")).unwrap();
    std::fs::write(dir.path().join("builds/prj_1/rev_1/index.html"), "<h1>Shop</h1>").unwrap();
    let spec = json!({
        "source": "Detected", "build": {"output_directory": null, "env": {}}, "services": [],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_1/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

pub(crate) fn state(
    dir: &TempDir,
    authority: impl CertificateAuthority + 'static,
    clock: &Arc<ManualClock>,
) -> Arc<RouterState> {
    // Test hosts like `shop.example.com` are not in real DNS: each leads to this server's address in `site`.
    let dns = crate::tls::SwitchableDns::pointing_at(&[std::net::IpAddr::from([95, 217, 0, 50])]);
    let certificates = Arc::new(Certificates::load(dir.path().join("certs"), authority).with_dns(dns));
    Arc::new(RouterState::new(dir.path()).with_clock(Arc::clone(clock)).with_tls(certificates))
}

/// `GET /` for `host` over HTTPS, trusting only `root`.
pub(crate) async fn https_get(
    address: std::net::SocketAddr,
    host: &str,
    root: &str,
) -> Result<String, String> {
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls::pki_types::pem::PemObject::pem_slice_iter(root.as_bytes()) {
        roots.add(cert.unwrap()).unwrap();
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).unwrap();
    let mut stream = connector.connect(name, stream).await.map_err(|e| e.to_string())?;
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.map_err(|e| e.to_string())?;
    Ok(answer)
}

async fn plain(state: &Arc<RouterState>, uri: &str, host: &str) -> (StatusCode, String, String) {
    let request = Request::builder().uri(uri).header("host", host).body(Body::empty()).unwrap();
    let response = router(Arc::clone(state)).oneshot(request).await.unwrap();
    let status = response.status();
    let location =
        response.headers().get("location").map(|l| l.to_str().unwrap().to_owned()).unwrap_or_default();
    let body =
        String::from_utf8_lossy(&response.into_body().collect().await.unwrap().to_bytes()).into_owned();
    (status, location, body)
}

#[tokio::test]
async fn serves_a_host_over_https_with_the_certificate_issued_for_it() {
    let dir = site();
    let authority = Arc::new(TestCa::new().unwrap());
    let state = state(&dir, Arc::clone(&authority), &Arc::new(ManualClock::at(0)));
    state.issue_certificates().await;
    assert_eq!(authority.issued(), ["shop.example.com"], "only hosts a public authority would issue for");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(crate::https::serve(
        listener,
        Arc::clone(&state),
        Arc::clone(state.certificates.as_ref().unwrap()),
    ));
    let answer = https_get(address, "shop.example.com", &authority.root_pem()).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("<h1>Shop</h1>"), "{answer}");
    // A name it has no certificate for gets no handshake.
    assert!(https_get(address, "shop.weft.test", &authority.root_pem()).await.is_err());
}

#[tokio::test]
async fn answers_the_challenge_then_sends_plain_http_to_https() {
    let dir = site();
    let state = state(&dir, TestCa::new().unwrap(), &Arc::new(ManualClock::at(0)));
    assert_eq!(
        plain(&state, "/", "shop.example.com").await.0,
        StatusCode::OK,
        "served while it has no certificate"
    );
    let certificates = state.certificates.as_ref().unwrap();
    certificates.put("abc", "abc.thumbprint");
    let (status, _, body) = plain(&state, "/.well-known/acme-challenge/abc", "shop.example.com").await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, "abc.thumbprint"));
    state.issue_certificates().await;
    let (status, location, _) = plain(&state, "/cart?item=7", "shop.example.com").await;
    assert_eq!(
        (status, location.as_str()),
        (StatusCode::PERMANENT_REDIRECT, "https://shop.example.com/cart?item=7")
    );
    assert_eq!(
        plain(&state, "/", "shop.weft.test").await.0,
        StatusCode::OK,
        "a host without one stays on HTTP"
    );
}

/// The router's own certificates for `dir`'s site, and its HTTPS listener's address.
async fn listening(dir: &TempDir) -> (std::net::SocketAddr, Arc<TestCa>, Arc<RouterState>) {
    let authority = Arc::new(TestCa::new().unwrap());
    let state = state(dir, Arc::clone(&authority), &Arc::new(ManualClock::at(0)));
    state.issue_certificates().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let certificates = Arc::clone(state.certificates.as_ref().unwrap());
    tokio::spawn(crate::https::serve(listener, Arc::clone(&state), certificates));
    (address, authority, state)
}

/// The values of `name` in the head of a raw HTTP answer.
fn header_values(answer: &str, name: &str) -> Vec<String> {
    let head = answer.split("\r\n\r\n").next().unwrap_or_default();
    let named = |line: &&str| line.split(':').next().is_some_and(|key| key.eq_ignore_ascii_case(name));
    head.lines().filter(named).map(|line| line.split_once(':').unwrap().1.trim().to_owned()).collect()
}

/// A browser that had a name over HTTPS here comes back to it over HTTPS alone (decision 0183): told so on every
/// answer over TLS, and on none over plain HTTP, where a man in the middle could say anything and browsers ignore it.
#[tokio::test]
async fn tells_browsers_to_come_back_over_https_alone_and_only_over_https() {
    let dir = site();
    let (address, authority, state) = listening(&dir).await;
    let answer = https_get(address, "shop.example.com", &authority.root_pem()).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(header_values(&answer, "strict-transport-security"), ["max-age=63072000"], "{answer}");
    for (uri, host) in [("/cart", "shop.example.com"), ("/", "shop.weft.test")] {
        let request = Request::builder().uri(uri).header("host", host).body(Body::empty()).unwrap();
        let response = router(Arc::clone(&state)).oneshot(request).await.unwrap();
        assert!(!response.headers().contains_key("strict-transport-security"), "{host}{uri} over plain HTTP");
    }
}

/// A deploy that says how long, and for which names, keeps its own word, as on Vercel: no second header beside it.
#[tokio::test]
async fn keeps_the_transport_security_a_deploy_sets_itself() {
    let dir = site();
    let spec_path = dir.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&spec_path).unwrap()).unwrap();
    let own = "max-age=31536000; includeSubDomains; preload";
    spec["headers"] = json!([{
        "source": "/(.*)", "headers": [["Strict-Transport-Security", own]], "when": {"has": [], "missing": []}
    }]);
    std::fs::write(&spec_path, spec.to_string()).unwrap();
    let (address, authority, _state) = listening(&dir).await;
    let answer = https_get(address, "shop.example.com", &authority.root_pem()).await.unwrap();
    assert_eq!(header_values(&answer, "strict-transport-security"), [own], "{answer}");
}

/// An authority that refuses everything, counting what it was asked.
#[derive(Default)]
struct Refusing(AtomicUsize);

impl CertificateAuthority for Refusing {
    async fn issue(&self, host: &str, _http01: &dyn Http01) -> Result<IssuedCertificate, CertError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(CertError::Refused { host: host.to_owned(), detail: "its DNS points elsewhere".to_owned() })
    }

    async fn issue_wildcard(&self, domain: &str, _dns01: &dyn Dns01) -> Result<IssuedCertificate, CertError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(CertError::Refused { host: format!("*.{domain}"), detail: "too many this week".to_owned() })
    }
}

#[tokio::test]
async fn asks_again_for_a_host_refused_six_times_in_a_row_an_hour_later() {
    let dir = site();
    let authority = Arc::new(Refusing::default());
    let clock = Arc::new(ManualClock::at(0));
    let state = state(&dir, Arc::clone(&authority), &clock);
    state.issue_certificates().await;
    state.issue_certificates().await;
    assert_eq!(authority.0.load(Ordering::SeqCst), 1);
    clock.advance(Duration::from_secs(3600));
    state.issue_certificates().await;
    assert_eq!(authority.0.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn renews_thirty_days_before_a_certificate_runs_out_and_keeps_it_across_restarts() {
    let dir = site();
    let authority = Arc::new(TestCa::new().unwrap());
    let clock = Arc::new(ManualClock::at(0));
    authority.valid_until(Timestamp::from_millis(0).plus(DAY * 31));
    let state = state(&dir, Arc::clone(&authority), &clock);
    state.issue_certificates().await;
    state.issue_certificates().await;
    assert_eq!(authority.issued().len(), 1);
    // A router started again serves what it kept, and asks for nothing new.
    let restarted = Arc::new(TestCa::new().unwrap());
    let again = self::state(&dir, Arc::clone(&restarted), &clock);
    again.issue_certificates().await;
    assert!(restarted.issued().is_empty() && again.certificates.as_ref().unwrap().has("shop.example.com"));
    clock.advance(DAY * 2);
    again.issue_certificates().await;
    assert_eq!(restarted.issued(), ["shop.example.com"], "not renewed with 29 days left");
}

/// A host a change to routes.json adds is asked for while another caller reads the change. The table before it lacks
/// the host, so a router whose previews wildcard was refused asked for nothing at all (wildcard-previews.feature, in a
/// features run on CI), and the preview waited for the next pass, 10 s later.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn asks_for_a_host_a_change_another_is_reading_adds() {
    let dir = site();
    let routes = dir.path().join("routes.json");
    let before = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    let after = std::fs::read_to_string(&routes).unwrap();
    std::fs::write(&routes, before.to_string()).unwrap();
    let authority = Arc::new(TestCa::new().unwrap());
    let state = state(&dir, Arc::clone(&authority), &Arc::new(ManualClock::at(0)));
    state.issue_certificates().await;
    assert!(authority.issued().is_empty(), "nothing a public authority issues for yet");

    std::fs::write(&routes, after).unwrap();
    // Held on a thread of its own, as a reader of the change holds it, until the pass has had time to finish without it.
    let (held, holding) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let reader = std::thread::spawn({
        let state = Arc::clone(&state);
        move || {
            let _reading = state.routes.hold_reading();
            held.send(()).unwrap();
            released.recv().unwrap();
        }
    });
    holding.recv().unwrap();
    let asking = tokio::spawn({
        let state = Arc::clone(&state);
        async move { state.issue_certificates().await }
    });
    // ast-grep-ignore: test-limit-counts-a-halt -- a moment in which it must not end yet.
    let early = tokio::time::timeout(Duration::from_millis(200), async {
        while !asking.is_finished() {
            tokio::task::yield_now().await;
        }
    })
    .await;
    release.send(()).unwrap();
    reader.join().unwrap();
    asking.await.unwrap();
    assert_eq!(
        authority.issued(),
        ["shop.example.com"],
        "the host the change adds (finished early: {})",
        early.is_ok()
    );
}

/// Plain HTTP for `host` from `peer`, carrying `key` as this server's own key when given.
async fn from(
    state: &Arc<RouterState>,
    peer: &str,
    (host, path): (&str, &str),
    key: Option<&str>,
) -> StatusCode {
    let mut request = Request::builder().uri(path).header("host", host);
    if let Some(key) = key {
        request = request.header(weft_contracts::LOCAL_KEY_HEADER, key);
    }
    let mut request = request.body(Body::empty()).unwrap();
    let peer = std::net::SocketAddr::new(peer.parse().unwrap(), 50_000);
    request.extensions_mut().insert(axum::extract::ConnectInfo(peer));
    router(Arc::clone(state)).oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn keeps_the_servers_own_requests_on_plain_http_where_they_were_sent() {
    let dir = site();
    std::fs::write(dir.path().join(weft_contracts::LOCAL_KEY_FILE), "our-key\n").unwrap();
    let state = state(&dir, TestCa::new().unwrap(), &Arc::new(ManualClock::at(0)));
    state.issue_certificates().await;
    let shop = ("shop.example.com", "/");
    // Its crons and background jobs follow no redirect: sent on to HTTPS, they would never reach the app.
    assert_eq!(from(&state, "127.0.0.1", shop, Some("our-key")).await, StatusCode::OK);
    assert_eq!(from(&state, "::1", shop, Some("our-key")).await, StatusCode::OK);
    // Nor does its smoke test's browser leave the port it was sent to: its grant is kept, on plain HTTP.
    let sign = |message: &[u8]| {
        use weft_ports::MessageAuth;
        weft_adapter_crypto::HmacSha256::derived_from("our-key", weft_contracts::SMOKE_GRANT_PURPOSE)
            .sign(message)
    };
    let smoke = format!("/?weft-smoke={}", weft_contracts::smoke_grant("shop.example.com", 60, sign));
    let with_grant = ("shop.example.com", smoke.as_str());
    assert_eq!(from(&state, "127.0.0.1", with_grant, None).await, StatusCode::SEE_OTHER);
    // Anyone else, or the server without its key, is sent to HTTPS as before.
    let redirect = StatusCode::PERMANENT_REDIRECT;
    assert_eq!(from(&state, "203.0.113.9", shop, Some("our-key")).await, redirect);
    assert_eq!(from(&state, "203.0.113.9", with_grant, None).await, redirect);
    assert_eq!(from(&state, "127.0.0.1", shop, Some("not-our-key")).await, redirect);
    assert_eq!(from(&state, "127.0.0.1", shop, None).await, redirect);
}

/// Asked to stop (systemd's SIGTERM), the listener takes no new connection, closes one waiting for its next request,
/// and returns once none is left (`stopping`).
#[tokio::test]
async fn stops_taking_connections_and_closes_those_idle_when_asked_to_stop() {
    let dir = site();
    let authority = Arc::new(TestCa::new().unwrap());
    let state = state(&dir, Arc::clone(&authority), &Arc::new(ManualClock::at(0)));
    state.issue_certificates().await;
    // Its port stays the test's once it is let go, so that no other test answers there.
    let (listener, kept) = weft_testkit::kept_listener();
    listener.set_nonblocking(true).unwrap();
    let listener = tokio::net::TcpListener::from_std(listener).unwrap();
    let (stopper, stop) = crate::Stop::new();
    let certificates = Arc::clone(state.certificates.as_ref().unwrap());
    let serving = tokio::spawn(crate::https::serve_until(listener, Arc::clone(&state), certificates, stop));
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls::pki_types::pem::PemObject::pem_slice_iter(authority.root_pem().as_bytes()) {
        roots.add(cert.unwrap()).unwrap();
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let name = rustls::pki_types::ServerName::try_from("shop.example.com").unwrap();
    let tcp = tokio::net::TcpStream::connect(kept.address()).await.unwrap();
    let mut kept_open = connector.connect(name, tcp).await.unwrap();
    kept_open.write_all(b"GET / HTTP/1.1\r\nHost: shop.example.com\r\n\r\n").await.unwrap();
    let mut answer = Vec::new();
    while !String::from_utf8_lossy(&answer).ends_with("<h1>Shop</h1>") {
        let mut chunk = [0_u8; 1024];
        let read = kept_open.read(&mut chunk).await.unwrap();
        assert!(read > 0, "closed before its answer");
        answer.extend_from_slice(&chunk[..read]);
    }
    stopper.stop();
    Limit::of(Duration::from_secs(5))
        .wait_for(serving)
        .await
        .expect("returned once nothing was in flight")
        .unwrap();
    let mut rest = Vec::new();
    let closed = Limit::of(Duration::from_secs(5)).wait_for(kept_open.read_to_end(&mut rest)).await;
    assert!(matches!(closed, Ok(Ok(0)) | Ok(Err(_))), "the idle connection is closed: {closed:?}");
    assert!(tokio::net::TcpStream::connect(kept.address()).await.is_err(), "no new connection is taken");
}
