//! `https.feature`: the router's HTTPS, with a client that trusts only the test authority's root.

use std::sync::Arc;

use cucumber::{then, when};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::world::Weft;

#[when("the server's router asks for the certificates it needs")]
async fn asks_for_certificates(world: &mut Weft) {
    world.router_state.clone().expect("no server is connected").issue_certificates().await;
}

/// `GET /` for `host` on the server's HTTPS listener, trusting only the test authority.
pub(super) async fn https_get(world: &Weft, host: &str) -> String {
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
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).unwrap();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let mut stream = connector.connect(name, stream).await.expect("no TLS handshake for that name");
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

#[then(expr = "{string} answers over HTTPS with {string}")]
async fn answers_over_https(world: &mut Weft, host: String, body: String) {
    let answer = https_get(world, &host).await;
    assert!(answer.starts_with("HTTP/1.1 200") && answer.trim_end().ends_with(&body), "{answer}");
}

#[then(expr = "plain HTTP to {string} is sent to {string}")]
async fn plain_http_is_sent(world: &mut Weft, url: String, to: String) {
    use tower::ServiceExt;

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

#[then(expr = "the authority was asked for {string} and nothing else")]
fn asked_only_for(world: &mut Weft, host: String) {
    assert_eq!(world.authority.as_ref().unwrap().issued(), [host]);
}
