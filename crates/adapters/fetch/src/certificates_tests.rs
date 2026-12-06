use std::net::SocketAddr;

use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, DnType, IsCa, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use weft_testkit::domain_check::{CANNED_TLS_NAME, CannedServers};

use super::*;

/// A server config answering for `CANNED_TLS_NAME` with `chain_pem` and `key_pem`.
fn serving(chain_pem: &str, key_pem: &str) -> Arc<ServerConfig> {
    let chain: Vec<CertificateDer<'static>> =
        CertificateDer::pem_slice_iter(chain_pem.as_bytes()).collect::<Result<_, _>>().unwrap();
    let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes()).unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    Arc::new(config)
}

/// Accepts TLS on `listener` with `config` for the life of the test, finishing each handshake.
fn serve(listener: TcpListener, config: Arc<ServerConfig>) -> tokio::task::JoinHandle<()> {
    let acceptor = TlsAcceptor::from(config);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let _ = acceptor.accept(stream).await;
            });
        }
    })
}

struct Stop(Vec<tokio::task::JoinHandle<()>>);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.iter().for_each(tokio::task::JoinHandle::abort);
    }
}

/// HTTPS on one port of 127.0.0.1 (a certificate a test authority signed), 127.0.0.2 (a self-signed one) and nothing
/// on 127.0.0.3, and a probe trusting only the test authority.
async fn on_this_machine() -> ((TlsProbe, CannedServers), Stop) {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, "Weft test authority");
    let authority = CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap();
    let key = KeyPair::generate().unwrap();
    let leaf = CertificateParams::new(vec![CANNED_TLS_NAME.to_owned()])
        .unwrap()
        .signed_by(&key, &authority)
        .unwrap();
    let trusted = serving(&format!("{}{}", leaf.pem(), authority.pem()), &key.serialize_pem());
    let alone = KeyPair::generate().unwrap();
    let self_signed =
        CertificateParams::new(vec![CANNED_TLS_NAME.to_owned()]).unwrap().self_signed(&alone).unwrap();
    let untrusted = serving(&self_signed.pem(), &alone.serialize_pem());

    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = first.local_addr().unwrap().port();
    let second = TcpListener::bind(SocketAddr::from(([127, 0, 0, 2], port))).await.unwrap();
    let servers = CannedServers {
        valid: "127.0.0.1".parse().unwrap(),
        untrusted: "127.0.0.2".parse().unwrap(),
        nothing: "127.0.0.3".parse().unwrap(),
    };
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(authority.pem().as_bytes()).unwrap()).unwrap();
    let probe = TlsProbe::trusting(roots, port, Duration::from_secs(3)).unwrap();
    ((probe, servers), Stop(vec![serve(first, trusted), serve(second, untrusted)]))
}

fn run(test: impl std::future::Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(test);
}

weft_testkit::certificate_probe_contract!(async on_this_machine(), run);

#[test]
fn says_what_is_wrong_with_the_certificate_it_was_answered_with() {
    run(async {
        let ((probe, servers), _stop) = on_this_machine().await;
        let other = probe.check("shop.another-name.com", servers.valid).await;
        assert_eq!(
            other,
            Err("the certificate HTTPS answers with at 127.0.0.1 is not for shop.another-name.com".to_owned())
        );
        let untrusted = probe.check(CANNED_TLS_NAME, servers.untrusted).await;
        assert_eq!(
            untrusted,
            Err("no authority browsers trust signed the certificate at 127.0.0.2".to_owned())
        );
        let nothing = probe.check(CANNED_TLS_NAME, servers.nothing).await;
        assert!(
            matches!(&nothing, Err(why) if why.starts_with("nothing answered HTTPS at 127.0.0.3")),
            "{nothing:?}"
        );
    });
}

/// What Weft's own router does for a name it holds no certificate for yet (decision 0018): no certificate to pick,
/// so rustls refuses the handshake.
#[derive(Debug)]
struct NoCertificateYet;

impl rustls::server::ResolvesServerCert for NoCertificateYet {
    fn resolve(&self, _: rustls::server::ClientHello<'_>) -> Option<Arc<rustls::sign::CertifiedKey>> {
        None
    }
}

#[test]
fn says_a_server_holding_no_certificate_for_the_name_has_none_yet() {
    run(async {
        let ((probe, _), _stop) = on_this_machine().await;
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(NoCertificateYet));
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 4], probe.port))).await.unwrap();
        let _serving = Stop(vec![serve(listener, Arc::new(config))]);
        let refused = probe.check(CANNED_TLS_NAME, "127.0.0.4".parse().unwrap()).await;
        assert_eq!(refused, Err(format!("HTTPS at 127.0.0.4 has no certificate for {CANNED_TLS_NAME} yet")));
    });
}
