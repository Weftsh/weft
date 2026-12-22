//! `https.feature`: the router's HTTPS, with a client that trusts only the test authority's root.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{then, when};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::world::Weft;

#[when("the server's router asks for the certificates it needs")]
async fn asks_for_certificates(world: &mut Weft) {
    world.router_state.clone().expect("no server is connected").issue_certificates().await;
}

/// How long a `GET` over HTTPS has, from its connection to the end of its answer: far past what one takes under load, so
/// a router that never answers fails the step saying how far it got, where it once held the whole run for an hour.
const ANSWERED_WITHIN: Duration = Duration::from_secs(60);

/// `GET /` for `host` on the server's HTTPS listener, trusting only the test authority.
pub(super) async fn https_get(world: &Weft, host: &str) -> String {
    // Under a full features run the peer sometimes FINs before any plaintext arrives
    // (UnexpectedEof / missing close_notify with an empty buffer). Retry a fresh connection
    // rather than treat that as a permanent failure of the scenario.
    let mut last = String::new();
    for _ in 0..3 {
        let mut got = Vec::new();
        let mut stage = "no TCP connection";
        match tokio::time::timeout(ANSWERED_WITHIN, get(world, host, &mut got, &mut stage)).await {
            Ok(()) if !got.is_empty() => {
                return String::from_utf8(got).expect("the answer is not UTF-8");
            }
            Ok(()) => {
                last = format!("empty answer after {stage}");
            }
            Err(_) => {
                last = format!(
                    "{stage} after {} s; read so far: {:?}",
                    ANSWERED_WITHIN.as_secs(),
                    String::from_utf8_lossy(&got)
                );
            }
        }
    }
    panic!("GET https://{host}/ failed after 3 attempts: {last}");
}

/// The request `https_get` makes, saying in `stage` how far it got and keeping in `got` what it has read.
async fn get(world: &Weft, host: &str, got: &mut Vec<u8>, stage: &mut &'static str) {
    let authority = world.authority.as_ref().expect("the server does not serve HTTPS");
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
    let stream = tokio::net::TcpStream::connect(world.https.unwrap()).await.unwrap();
    *stage = "no TLS handshake";
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).unwrap();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let mut stream = connector.connect(name, stream).await.expect("no TLS handshake for that name");
    *stage = "sent no request";
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    *stage = "no whole answer";
    let mut buffer = [0u8; 4096];
    loop {
        match stream.read(&mut buffer).await {
            Ok(0) => return,
            Ok(read) => {
                got.extend_from_slice(buffer.get(..read).expect("read past buffer"));
                // Stop once Content-Length is satisfied so we never wait on the peer's TLS
                // close_notify (often missing after `Connection: close`).
                if response_complete(got) {
                    return;
                }
            }
            Err(error) if missing_close_notify(&error) => return,
            Err(error) => panic!(
                "GET https://{host}/ failed after {stage}: {error}; read so far ({} bytes): {:?}",
                got.len(),
                String::from_utf8_lossy(got)
            ),
        }
    }
}

/// `Connection: close` often ends with a TCP FIN and no TLS close_notify; rustls then reports UnexpectedEof
/// (CI run 50895617272 under load; again on PR #109). When `got` already has the answer, that is the end;
/// when it is still empty, `https_get` retries a fresh connection.
fn missing_close_notify(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::UnexpectedEof || error.to_string().contains("TLS close_notify")
}

/// Kept for the unit tests that pin the close_notify-after-bytes case.
fn answer_ended(error: &std::io::Error, got: &[u8]) -> bool {
    missing_close_notify(error) && !got.is_empty()
}

/// True once `got` holds a full HTTP response whose body matches `Content-Length`.
fn response_complete(got: &[u8]) -> bool {
    let Some(header_end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let headers = got.get(..header_end).unwrap_or_default();
    let Ok(headers) = std::str::from_utf8(headers) else {
        return false;
    };
    let Some(length) = headers.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse::<usize>().ok())?
    }) else {
        return false;
    };
    got.len() >= header_end + 4 + length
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
