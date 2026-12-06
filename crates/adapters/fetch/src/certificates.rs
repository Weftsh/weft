//! `CertificateProbe` over rustls (decision 0098): a TLS handshake with one of production's addresses, the custom
//! domain as its name, the certificate checked as a browser checks it (for that name, unexpired, signed by an
//! authority the system trusts), and nothing sent once it is done. Only the address it is given is connected to.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{AlertDescription, CertificateError, ClientConfig, RootCertStore};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use weft_ports::CertificateProbe;

/// How long a check waits for its handshake.
const WITHIN: Duration = Duration::from_secs(3);

/// HTTPS on one port of each address it is asked about.
#[derive(Clone)]
pub struct TlsProbe {
    connector: TlsConnector,
    port: u16,
    within: Duration,
}

impl std::fmt::Debug for TlsProbe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsProbe").field("port", &self.port).finish_non_exhaustive()
    }
}

impl TlsProbe {
    /// Trusts the authorities the system trusts (its store, or the bundle at `SSL_CERT_FILE`), on `port`: 443, or
    /// wherever the operator's routers serve HTTPS.
    pub fn on(port: u16) -> io::Result<Self> {
        let found = rustls_native_certs::load_native_certs();
        let mut roots = RootCertStore::empty();
        let (added, _) = roots.add_parsable_certificates(found.certs);
        if added == 0 {
            let why = found.errors.first().map_or_else(|| "none found".to_owned(), ToString::to_string);
            return Err(io::Error::new(io::ErrorKind::NotFound, format!("no trusted authorities: {why}")));
        }
        Self::trusting(roots, port, WITHIN)
    }

    /// Trusts exactly `roots`, on `port`, waiting `within` for a handshake: for tests on this machine.
    pub fn trusting(roots: RootCertStore, port: u16, within: Duration) -> io::Result<Self> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self { connector: TlsConnector::from(Arc::new(config)), port, within })
    }
}

/// Why a handshake did not prove a certificate valid for `domain`, in a few words.
fn why(error: &io::Error, domain: &str, address: IpAddr) -> String {
    let rustls = error.get_ref().and_then(|inner| inner.downcast_ref::<rustls::Error>());
    match rustls {
        Some(rustls::Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
        )) => format!("the certificate HTTPS answers with at {address} is not for {domain}"),
        Some(rustls::Error::InvalidCertificate(
            CertificateError::UnknownIssuer | CertificateError::BadSignature,
        )) => {
            format!("no authority browsers trust signed the certificate at {address}")
        }
        Some(rustls::Error::InvalidCertificate(
            CertificateError::Expired | CertificateError::ExpiredContext { .. },
        )) => format!("the certificate at {address} has expired"),
        // How servers refuse a name they hold no certificate for: rustls (Weft's own router) says AccessDenied.
        Some(rustls::Error::AlertReceived(
            AlertDescription::HandshakeFailure
            | AlertDescription::UnrecognisedName
            | AlertDescription::InternalError
            | AlertDescription::AccessDenied,
        )) => format!("HTTPS at {address} has no certificate for {domain} yet"),
        Some(other) => format!("HTTPS at {address}: {other}"),
        None => format!("HTTPS at {address}: {error}"),
    }
}

impl CertificateProbe for TlsProbe {
    async fn check(&self, domain: &str, address: IpAddr) -> Result<(), String> {
        let name = ServerName::try_from(domain.to_owned()).map_err(|e| format!("{domain}: {e}"))?;
        let handshake = async {
            let tcp = TcpStream::connect((address, self.port))
                .await
                .map_err(|e| format!("nothing answered HTTPS at {address}: {e}"))?;
            self.connector.connect(name, tcp).await.map(drop).map_err(|e| why(&e, domain, address))
        };
        tokio::time::timeout(self.within, handshake).await.unwrap_or_else(|_| {
            Err(format!("HTTPS at {address} did not answer within {} seconds", self.within.as_secs()))
        })
    }
}

#[cfg(test)]
#[path = "certificates_tests.rs"]
mod tests;
