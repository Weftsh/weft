use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Arc;

use rcgen::{CertificateParams, KeyPair};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use weft_testkit::TempDir;

use super::*;

/// What serves HTTPS for `name` behind a certificate that Mozilla's roots do not hold, and that certificate as a PEM file
/// holds one.
pub(crate) fn own_certificate(name: &str) -> (Arc<ServerConfig>, String) {
    let key = KeyPair::generate().unwrap();
    let own = CertificateParams::new(vec![name.to_owned()]).unwrap().self_signed(&key).unwrap();
    let chain = vec![CertificateDer::from_pem_slice(own.pem().as_bytes()).unwrap()];
    let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, PrivateKeyDer::from_pem_slice(key.serialize_pem().as_bytes()).unwrap())
        .unwrap();
    (Arc::new(config), own.pem())
}

/// The releases in `published` at an HTTPS address behind a certificate that Mozilla's roots do not hold: the address,
/// and the certificate as a PEM file holds one.
pub(crate) fn behind_its_own_certificate(published: &Path) -> (String, String) {
    let (config, own) = own_certificate("127.0.0.1");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("https://{}", listener.local_addr().unwrap());
    let published = published.to_path_buf();
    // Ends with the test's process: it waits for the next request.
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = StreamOwned::new(ServerConnection::new(Arc::clone(&config)).unwrap(), stream);
            let mut asked = String::new();
            // A client that does not trust the certificate leaves here.
            if BufReader::new(&mut stream).read_line(&mut asked).is_err() {
                continue;
            }
            let path = asked.split(' ').nth(1).unwrap().trim_start_matches('/');
            let body = std::fs::read(published.join(path)).unwrap();
            let head =
                format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
            stream.write_all(&[head.as_bytes(), &body].concat()).unwrap();
            stream.conn.send_close_notify();
            stream.flush().unwrap();
        }
    });
    (url, own)
}

pub(crate) fn file(dir: &TempDir, name: &str, text: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn fetches_a_release_behind_a_certificate_that_the_named_roots_hold() {
    let dir = TempDir::new("release-roots");
    file(&dir, "SHA256SUMS", "sums");
    let (address, own) = behind_its_own_certificate(dir.path());
    let url = format!("{address}/SHA256SUMS");
    let refused = fetch(&url, None).unwrap_err();
    assert!(refused.contains("invalid peer certificate: UnknownIssuer"), "{refused}");
    assert_eq!(fetch(&url, Some(&file(&dir, "own.pem", &own))).unwrap(), b"sums");
}

#[test]
fn refuses_a_release_behind_a_certificate_that_the_named_roots_do_not_hold_either() {
    let dir = TempDir::new("release-other-roots");
    file(&dir, "SHA256SUMS", "sums");
    let (address, _) = behind_its_own_certificate(dir.path());
    let (_, another) = behind_its_own_certificate(dir.path());
    let url = format!("{address}/SHA256SUMS");
    let named = file(&dir, "another.pem", &another);
    let refused = fetch(&url, Some(&named)).unwrap_err();
    let unknown = "invalid peer certificate: UnknownIssuer";
    let by_it = "invalid peer certificate: BadSignature";
    let both = format!("{unknown} (SSL_CERT_FILE names {}, and by it: {by_it})", named.display());
    assert!(refused.contains(&both), "{refused}");
    let unread = fetch(&url, Some(&dir.path().join("nothing.pem"))).unwrap_err();
    assert!(unread.contains("invalid peer certificate"), "{unread}");
    assert!(unread.contains("could not read the root certificates in"), "{unread}");
}

/// Whoever serves releases may close a kept connection just as the next file is asked for on it.
#[test]
fn keeps_no_connection_from_one_file_of_a_release_to_the_next() {
    let releases = weft_testkit::closing::Closing::after(1, "sums");
    let client = client(None);
    for _ in 0..2 {
        assert_eq!(client.get(&releases.url).call().unwrap().body_mut().read_to_string().unwrap(), "sums");
    }
}
