//! The channel's TLS, end to end in memory: each end pinned to the other's router key, and each attack on it refused in
//! the handshake.

use std::sync::Arc;

use rustls::client::ResolvesClientCert;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::sign::CertifiedKey;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::{TlsAcceptor, TlsConnector};
use weft_adapter_crypto::{RouterKey, ed25519_spki};
use weft_testkit::TempDir;

use super::*;

/// A router's key, kept in a folder of its own.
fn router(dir: &TempDir, name: &str) -> RouterKey {
    RouterKey::kept_at(&dir.path().join(name)).unwrap()
}

fn spki(key: &RouterKey) -> Vec<u8> {
    ed25519_spki(&key.public_key()).unwrap()
}

/// A handshake between `client` and `server` over a pipe in memory, with a byte sent each way once it is made: the
/// key the server saw the client prove, or why either end gave up.
async fn handshake(client: rustls::ClientConfig, server: rustls::ServerConfig) -> Result<Vec<u8>, String> {
    let (near, far) = tokio::io::duplex(64 * 1024);
    let serving = tokio::spawn(async move {
        let mut stream = TlsAcceptor::from(Arc::new(server)).accept(far).await.map_err(|e| e.to_string())?;
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await.map_err(|e| e.to_string())?;
        stream.write_all(&byte).await.map_err(|e| e.to_string())?;
        stream.flush().await.map_err(|e| e.to_string())?;
        peer_key(stream.get_ref().1.peer_certificates()).ok_or_else(|| "no peer key".to_owned())
    });
    let name = ServerName::try_from(HOP_NAME).unwrap();
    let client_side = async {
        let mut stream =
            TlsConnector::from(Arc::new(client)).connect(name, near).await.map_err(|e| e.to_string())?;
        stream.write_all(b"x").await.map_err(|e| e.to_string())?;
        stream.flush().await.map_err(|e| e.to_string())?;
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await.map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    };
    let client_result = client_side.await;
    let server_result = serving.await.map_err(|e| e.to_string())?;
    client_result?;
    server_result
}

#[tokio::test]
async fn two_routers_reach_each_other_each_pinned_to_the_others_key() {
    let dir = TempDir::new("hop-pinned");
    let (a, b) = (router(&dir, "a"), router(&dir, "b"));
    let client = HopKey::of(&a).unwrap().client(spki(&b)).unwrap();
    let server = HopKey::of(&b).unwrap().server(vec![spki(&a)]).unwrap();
    assert_eq!(handshake(client, server).await, Ok(spki(&a)), "b knows it was a that called");
}

#[tokio::test]
async fn refuses_a_router_whose_key_its_table_does_not_list() {
    let dir = TempDir::new("hop-unlisted");
    let (a, b, c) = (router(&dir, "a"), router(&dir, "b"), router(&dir, "c"));
    let client = HopKey::of(&a).unwrap().client(spki(&b)).unwrap();
    let server = HopKey::of(&b).unwrap().server(vec![spki(&c)]).unwrap();
    assert!(handshake(client, server).await.is_err(), "a server outside the team, or one not yet listed");
}

#[tokio::test]
async fn refuses_a_router_that_answers_with_another_key() {
    let dir = TempDir::new("hop-impostor");
    let (a, b, c) = (router(&dir, "a"), router(&dir, "b"), router(&dir, "c"));
    // a means to reach b, and c answers at b's address.
    let client = HopKey::of(&a).unwrap().client(spki(&b)).unwrap();
    let server = HopKey::of(&c).unwrap().server(vec![spki(&a)]).unwrap();
    let refused = handshake(client, server).await.unwrap_err();
    assert!(
        refused.contains("ApplicationVerificationFailure") || refused.contains("certificate"),
        "{refused}"
    );
}

#[tokio::test]
async fn refuses_a_program_with_no_key_of_its_own() {
    let dir = TempDir::new("hop-anonymous");
    let b = router(&dir, "b");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Pinned { allowed: vec![spki(&b)], algorithms: provider.signature_verification_algorithms };
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    let server = HopKey::of(&b).unwrap().server(vec![spki(&b)]).unwrap();
    assert!(handshake(client, server).await.is_err(), "an app on a listed server has no key to show");
}

/// Shows `certificate` whatever it is asked, signing with `key`.
#[derive(Debug)]
struct Shows(Arc<CertifiedKey>);

impl ResolvesClientCert for Shows {
    fn resolve(&self, _issuers: &[&[u8]], _schemes: &[rustls::SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }

    fn has_certs(&self) -> bool {
        true
    }
}

#[tokio::test]
async fn refuses_a_listed_routers_certificate_shown_without_its_key() {
    let dir = TempDir::new("hop-replayed");
    let (a, b, c) = (router(&dir, "a"), router(&dir, "b"), router(&dir, "c"));
    // c has a's certificate, which a showed in the open, but signs with its own key.
    let shown = CertificateDer::from(a.certificate(HOP_NAME).unwrap().certificate);
    let own = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(c.certificate(HOP_NAME).unwrap().private_key));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let signing = provider.key_provider.load_private_key(own).unwrap();
    let verifier = Pinned { allowed: vec![spki(&b)], algorithms: provider.signature_verification_algorithms };
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .unwrap()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_client_cert_resolver(Arc::new(Shows(Arc::new(CertifiedKey::new(vec![shown], signing)))));
    let server = HopKey::of(&b).unwrap().server(vec![spki(&a)]).unwrap();
    assert!(handshake(client, server).await.is_err(), "the handshake's signature is checked against a's key");
}

#[test]
fn reads_the_key_a_certificate_holds_as_routing_tables_pin_it() {
    let dir = TempDir::new("hop-peer-key");
    let a = router(&dir, "a");
    let certificate = CertificateDer::from(a.certificate(HOP_NAME).unwrap().certificate);
    assert_eq!(peer_key(Some(&[certificate])), Some(spki(&a)));
    assert_eq!(peer_key(None), None);
    assert_eq!(peer_key(Some(&[CertificateDer::from(b"not a certificate".to_vec())])), None);
}
