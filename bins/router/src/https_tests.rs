//! The TLS handshake held to its time limit: a client that never ends it holds no connection open.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncWriteExt, DuplexStream};
use weft_adapter_fakes::{ManualClock, TestCa};
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::serve::tls_tests::{site, state};

/// How long each handshake here is given.
const WITHIN: Duration = Duration::from_millis(300);

/// A router with a certificate for `shop.example.com` from the test authority, what it answers visitors' handshakes
/// with, and that authority's root.
async fn router() -> (weft_testkit::TempDir, Arc<RouterState>, Arc<rustls::ServerConfig>, String) {
    let dir = site();
    let authority = Arc::new(TestCa::new().unwrap());
    let state = state(&dir, Arc::clone(&authority), &Arc::new(ManualClock::at(0)));
    state.issue_certificates().await;
    let visitors = for_visitors(Arc::clone(state.certificates.as_ref().unwrap())).unwrap();
    (dir, state, visitors, authority.root_pem())
}

/// What a client sends first, its ClientHello for `host`.
fn client_hello(host: &str) -> Vec<u8> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).unwrap();
    let mut client = rustls::ClientConnection::new(Arc::new(config), name).unwrap();
    let mut hello = Vec::new();
    while client.wants_write() {
        client.write_tls(&mut hello).unwrap();
    }
    hello
}

/// The handshake on `server`, timed, and given up by the test itself long after its limit.
async fn shake(
    state: &RouterState,
    server: DuplexStream,
    visitors: Arc<rustls::ServerConfig>,
) -> (bool, Duration) {
    let started = Instant::now();
    let shaken = Limit::of(Duration::from_secs(5))
        .wait_for(shaken(state, server, visitors, false, WITHIN))
        .await
        .expect("the router gave the handshake up");
    (shaken.is_some(), started.elapsed())
}

/// A slow client starts its handshake and never sends the rest of its ClientHello, to hold the connection open.
#[tokio::test]
async fn closes_a_connection_whose_client_hello_never_ends() {
    let (_dir, state, visitors, _root) = router().await;
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let hello = client_hello("shop.example.com");
    client.write_all(hello.get(..20).unwrap()).await.unwrap();
    let (shaken, took) = shake(&state, server, visitors).await;
    assert!(!shaken);
    assert!(took >= WITHIN, "{took:?}");
}

/// A slow client sends its whole ClientHello, is answered, and never sends its last message.
#[tokio::test]
async fn closes_a_connection_whose_handshake_never_ends() {
    let (_dir, state, visitors, _root) = router().await;
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    client.write_all(&client_hello("shop.example.com")).await.unwrap();
    let (shaken, took) = shake(&state, server, visitors).await;
    assert!(!shaken);
    assert!(took >= WITHIN, "{took:?}");
}

/// On a paused clock, by which the router's limit goes too: a halt moves neither.
#[tokio::test(start_paused = true)]
async fn takes_a_visitor_whose_handshake_ends_in_time() {
    let (_dir, state, visitors, root) = router().await;
    let (client, server) = tokio::io::duplex(64 * 1024);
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
    let name = rustls::pki_types::ServerName::try_from("shop.example.com").unwrap();
    let connecting = tokio::spawn(tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, client));
    let (shaken, _took) = shake(&state, server, visitors).await;
    assert!(shaken, "the visitor's handshake ended");
    assert!(connecting.await.unwrap().is_ok());
}
