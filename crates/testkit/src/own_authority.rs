//! A vendor over HTTPS behind a certificate that only an authority of its own holds, as one is where a network's proxy
//! opens every connection. What a test of an outbound client needs to show whose word it takes for a certificate
//! (decisions 2001 and 2228): the authority as a file that `SSL_CERT_FILE` may name, and what reached the vendor.

use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::TempDir;
use crate::redirect::{listen, read_head};

/// A vendor at [`OwnAuthority::url`] that nobody trusts who does not trust the authority in [`OwnAuthority::file`].
#[derive(Debug)]
pub struct OwnAuthority {
    /// `https://127.0.0.1:<port>`: what a client is told its vendor's API is.
    pub url: String,
    dir: TempDir,
    reached: Arc<Mutex<Vec<String>>>,
}

impl OwnAuthority {
    /// Answers each call with the status and the JSON that `answer` gives for its method and path (`GET /user`).
    pub fn start(answer: impl Fn(&str) -> (u16, &'static str) + Send + Sync + 'static) -> Self {
        let dir = TempDir::new("own-authority");
        let config = Arc::new(certified_by_its_own(&dir.path().join("authority.pem")));
        let (reached, answer) = (Arc::new(Mutex::new(Vec::new())), Arc::new(answer));
        let kept = Arc::clone(&reached);
        let url = listen(move |stream| {
            let (config, kept, answer) = (Arc::clone(&config), Arc::clone(&kept), Arc::clone(&answer));
            // Each connection apart: a client may hold one open while it makes the next.
            thread::spawn(move || serve(stream, config, &kept, &*answer));
        });
        Self { url: url.replacen("http://", "https://", 1), dir, reached }
    }

    /// The authority's certificate in a PEM file, there for as long as this is.
    pub fn file(&self) -> PathBuf {
        self.dir.path().join("authority.pem")
    }

    /// Each call that reached it, in order: its method and path. One whose client refused the certificate is none.
    pub fn reached(&self) -> Vec<String> {
        self.reached.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// Makes an authority, writes its certificate to `file`, and has it vouch for a server at `127.0.0.1`.
fn certified_by_its_own(file: &Path) -> ServerConfig {
    let mut params = CertificateParams::default();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let key = KeyPair::generate().expect("the authority's key");
    let authority = params.self_signed(&key).expect("the authority's certificate");
    std::fs::write(file, authority.pem()).expect("write the authority down");
    let issuer = Issuer::new(params, key);
    let key = KeyPair::generate().expect("the server's key");
    let server = CertificateParams::new(vec!["127.0.0.1".to_owned()])
        .and_then(|params| params.signed_by(&key, &issuer))
        .expect("the server's certificate");
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(key.serialize_der()));
    ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("ring's versions of TLS")
        .with_no_client_auth()
        .with_single_cert(vec![server.der().clone()], key)
        .expect("a certificate and its key")
}

/// Answers one call, and closes the connection.
fn serve(
    stream: TcpStream,
    config: Arc<ServerConfig>,
    reached: &Mutex<Vec<String>>,
    answer: &dyn Fn(&str) -> (u16, &'static str),
) {
    let tls = ServerConnection::new(config).expect("a TLS server");
    let mut stream = BufReader::new(StreamOwned::new(tls, stream));
    let head = read_head(&mut stream);
    // A client that does not trust the certificate leaves before it asks anything.
    let Some(first) = head.lines().next() else { return };
    let call = first.split(' ').take(2).collect::<Vec<_>>().join(" ");
    let lower = head.to_ascii_lowercase();
    let length = lower.lines().find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok());
    let _ = std::io::copy(&mut (&mut stream).take(length.unwrap_or(0)), &mut std::io::sink());
    let (status, body) = answer(&call);
    reached.lock().unwrap_or_else(PoisonError::into_inner).push(call);
    let stream = stream.get_mut();
    // A client that hung up has nothing more to learn.
    let _ = write!(
        stream,
        "HTTP/1.1 {status} Said\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.conn.send_close_notify();
    let _ = stream.flush();
}
