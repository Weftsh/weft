//! `https.feature`: the router's HTTPS, with a client that trusts only the test authority's root.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::task::JoinHandle;

use super::time_that_ran::Limit;
use crate::world::Weft;

#[when("the server's router asks for the certificates it needs")]
async fn asks_for_certificates(world: &mut Weft) {
    world.router_state.clone().expect("no server is connected").issue_certificates().await;
}

/// Writes in the router's table which server the edge address is at, in place of the control plane.
/// Every name leads to 127.0.0.1 here (`AlwaysResolves`), so that is the address.
fn edge_address_at(world: &Weft, server: &str) {
    let routes = world.agent_data.as_ref().expect("no server is connected").path().join("routes.json");
    let mut table: weft_contracts::RoutingTable =
        serde_json::from_slice(&std::fs::read(&routes).unwrap()).unwrap();
    let address = std::net::Ipv4Addr::LOCALHOST.into();
    table.edge_at = Some(weft_contracts::EdgeAt { address, server: Some(server.to_owned()) });
    std::fs::write(&routes, serde_json::to_vec(&table).unwrap()).unwrap();
    world.authority.as_ref().expect("the server does not serve HTTPS").find_nobody(server != "srv_1");
}

#[given("the team's edge address still leads to the server shop ran on, which stopped")]
fn edge_address_at_the_stopped_server(world: &mut Weft) {
    edge_address_at(world, "srv_stopped");
}

#[when("the edge address moves to this server")]
fn edge_address_moves_here(world: &mut Weft) {
    edge_address_at(world, "srv_1");
}

#[when("10 seconds later the server's router looks at its certificates again")]
async fn looks_again(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(10));
    asks_for_certificates(world).await;
}

#[then(expr = "{string} has no certificate yet")]
async fn has_no_certificate(world: &mut Weft, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let issued = world.authority.as_ref().unwrap().issued();
    assert!(!issued.contains(&host), "{issued:?}");
}

/// How long a `GET` over HTTPS has, from its connection to the end of its answer: far past what one takes under load, so
/// a router that never answers fails the step saying how far it got, where it once held the whole run for an hour.
pub(super) const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// `GET /` for `host` on the server's HTTPS listener, trusting only the test authority.
pub(super) async fn https_get(world: &Weft, host: &str) -> String {
    let authority = world.authority.as_ref().expect("the server does not serve HTTPS");
    let asked = ask(world.https.unwrap(), authority.root_pem(), host.to_owned()).await;
    asked.unwrap_or_else(|died| std::panic::resume_unwind(died.into_panic()))
}

/// The request on a task of its own, never on the thread that polls every scenario: while another scenario's step kept
/// that one busy, the router's limit on a handshake (10 s) ran out on this request (CI run 51062250512).
fn ask(address: SocketAddr, root: String, host: String) -> JoinHandle<String> {
    tokio::spawn(async move {
        let answered = answer_at(address, &root, &host, "").await;
        answered.unwrap_or_else(|unanswered| panic!("{}", unanswered.why))
    })
}

/// A request over HTTPS that got no whole answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unanswered {
    /// Whether the connection was refused before a request could be sent on it: at the TCP, or at the TLS.
    pub(super) refused: bool,
    pub(super) why: String,
}

const NO_CONNECTION: &str = "no TCP connection";
const NO_HANDSHAKE: &str = "no TLS handshake";

/// What the router serving HTTPS at `address` answers `GET /` for `host`, sent with `headers` (each line whole), to a
/// client that trusts `root` alone.
pub(super) async fn answer_at(
    address: SocketAddr,
    root: &str,
    host: &str,
    headers: &str,
) -> Result<String, Unanswered> {
    let mut got = Vec::new();
    let mut stage = NO_CONNECTION;
    let answered = get(address, root, (host, headers), &mut got, &mut stage);
    let ended = match Limit::of(ANSWERED_WITHIN).wait_for(answered).await {
        Ok(Ok(())) => return Ok(String::from_utf8(got).expect("the answer is not UTF-8")),
        Ok(Err(error)) => error.to_string(),
        Err(_) => format!("nothing more in {} s", ANSWERED_WITHIN.as_secs()),
    };
    let read = String::from_utf8_lossy(&got);
    Err(Unanswered {
        refused: stage == NO_CONNECTION || stage == NO_HANDSHAKE,
        why: format!("GET https://{host}/ had {stage}: {ended}; read so far: {read:?}"),
    })
}

/// A TLS client that trusts the authority with the certificate `root`, in PEM, alone.
fn trusting(root: &str) -> rustls::ClientConfig {
    let mut roots = rustls::RootCertStore::empty();
    for cert in rustls::pki_types::pem::PemObject::pem_slice_iter(root.as_bytes()) {
        roots.add(cert.unwrap()).unwrap();
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth()
}

/// The request `answer_at` makes, saying in `stage` how far it got and keeping in `got` what it has read.
async fn get(
    address: SocketAddr,
    root: &str,
    (host, headers): (&str, &str),
    got: &mut Vec<u8>,
    stage: &mut &'static str,
) -> std::io::Result<()> {
    let config = trusting(root);
    let stream = tokio::net::TcpStream::connect(address).await?;
    *stage = NO_HANDSHAKE;
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).unwrap();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let mut stream = connector.connect(name, stream).await?;
    *stage = "sent no request";
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\n{headers}Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await?;
    // Written, some of it may wait in the TLS session yet, when the socket could not take it at once: the router then
    // hears no request, and closes the connection after its thirty seconds.
    stream.flush().await?;
    *stage = "no whole answer";
    let mut buffer = [0u8; 4096];
    loop {
        match stream.read(&mut buffer).await {
            Ok(0) => return Ok(()),
            Ok(read) => got.extend_from_slice(buffer.get(..read).expect("read past buffer")),
            Err(error) if answer_ended(&error, got) => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}

/// `Connection: close` often ends with a TCP FIN and no TLS close_notify; rustls then reports UnexpectedEof
/// after the HTTP answer is already in `got` (CI run 50895617272 under load).
fn answer_ended(error: &std::io::Error, got: &[u8]) -> bool {
    error.kind() == std::io::ErrorKind::UnexpectedEof && !got.is_empty()
}

#[cfg(test)]
#[path = "https_tests.rs"]
mod tests;

#[then(expr = "{string} answers over HTTPS with {string}")]
async fn answers_over_https(world: &mut Weft, host: String, body: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let answer = https_get(world, &host).await;
    assert!(answer.starts_with("HTTP/1.1 200") && answer.trim_end().ends_with(&body), "{answer}");
}

#[then(expr = "plain HTTP to {string} is sent to {string}")]
async fn plain_http_is_sent(world: &mut Weft, url: String, to: String) {
    use tower::ServiceExt;

    let url = super::hosts::scoped_url(world, &url).await;
    let to = super::hosts::scoped_url(world, &to).await;
    let (host, path) = url.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap();
    let request = axum::http::Request::builder()
        .uri(path)
        .header("host", host)
        .body(axum::body::Body::empty())
        .unwrap();
    let app = weft_router::router(world.router_state.clone().expect("no server is connected"));
    let response = app.oneshot(request).await.unwrap();
    let location = response.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or_default();
    assert_eq!((response.status().as_u16(), location), (308, to.as_str()));
}

#[then(expr = "{string} answers over HTTPS telling the browser to use HTTPS alone there for two years")]
async fn tells_the_browser_to_use_https_alone(world: &mut Weft, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    let answer = https_get(world, &host).await;
    let head = answer.split("\r\n\r\n").next().unwrap_or_default();
    let told: Vec<&str> = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(name, _)| name.eq_ignore_ascii_case("strict-transport-security"))
        .map(|(_, value)| value.trim())
        .collect();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(told, ["max-age=63072000"], "{head}");
}

#[then(expr = "plain HTTP to {string} tells the browser nothing of the kind")]
async fn plain_http_tells_nothing(world: &mut Weft, url: String) {
    use tower::ServiceExt;

    let url = super::hosts::scoped_url(world, &url).await;
    let (host, path) = url.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap();
    let request = axum::http::Request::builder()
        .uri(path)
        .header("host", host)
        .body(axum::body::Body::empty())
        .unwrap();
    let app = weft_router::router(world.router_state.clone().expect("no server is connected"));
    let response = app.oneshot(request).await.unwrap();
    assert!(!response.headers().contains_key("strict-transport-security"), "{:?}", response.headers());
}

#[then(expr = "the authority was asked for {string} and nothing else")]
async fn asked_only_for(world: &mut Weft, host: String) {
    let host = super::hosts::scoped_host(world, &host).await;
    assert_eq!(world.authority.as_ref().unwrap().issued(), [host]);
}
