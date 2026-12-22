//! Reaching another of the team's routers (decision 0071): the one an app that moved from here now runs behind,
//! at its address, as any client would reach it. Over HTTPS, with the app's name in SNI and the router's certificate
//! checked for that name, when this router serves HTTPS; over plain HTTP only where routers serve no TLS (local runs
//! and tests). The authority's HTTP-01 challenges go over plain HTTP, as the authority itself sends them.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use hyper_util::rt::TokioIo;
use rustls::RootCertStore;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::hop::{HOP_NAME, HopKey};

/// One connection to another router, ready for one request after another.
pub(crate) type Sender = hyper::client::conn::http1::SendRequest<Body>;

/// How long a connection to another router may take before it counts as not answering.
const CONNECT_WITHIN: Duration = Duration::from_secs(5);

/// How this router reaches the others: on the ports it listens on itself, every router's being the same.
#[derive(Clone)]
pub struct Forwarder {
    /// The port routers take plain HTTP on.
    plain: u16,
    /// The port routers take HTTPS on, and what checks their certificates, when they serve it.
    tls: Option<(u16, TlsConnector)>,
    /// What this router proves itself with to the team's other routers (decision 0167), once it has a key.
    hop: Option<Arc<HopKey>>,
}

impl std::fmt::Debug for Forwarder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let tls = self.tls.as_ref().map(|(port, _)| port);
        let hop = self.hop.is_some();
        f.debug_struct("Forwarder").field("plain", &self.plain).field("tls", &tls).field("hop", &hop).finish()
    }
}

impl Forwarder {
    /// Routers that take plain HTTP alone, on `port`.
    #[must_use]
    pub const fn plain(port: u16) -> Self {
        Self { plain: port, tls: None, hop: None }
    }

    /// Routers that take plain HTTP on `plain` and HTTPS on `tls`, with certificates from an authority in `roots`.
    #[must_use]
    pub fn tls(plain: u16, tls: u16, roots: RootCertStore) -> Self {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map(|config| config.with_root_certificates(roots).with_no_client_auth());
        // The provider's own defaults always include a version, so this never falls back in practice.
        let tls = config.ok().map(|config| (tls, TlsConnector::from(Arc::new(config))));
        Self { plain, tls, hop: None }
    }

    /// Proves this router to the team's other routers with `key`, over the channel between them (decision 0167).
    #[must_use]
    pub fn with_hop(mut self, key: HopKey) -> Self {
        self.hop = Some(Arc::new(key));
        self
    }

    /// Whether visitors come to this router by `port`, every router's ports being the same.
    pub(crate) fn takes(&self, port: u16) -> bool {
        port == self.plain || self.tls_port() == Some(port)
    }

    /// What this router proves itself with to the team's other routers, once it has a key.
    pub(crate) fn hop(&self) -> Option<&HopKey> {
        self.hop.as_deref()
    }

    /// The port routers take HTTPS on, when they serve it.
    pub(crate) fn tls_port(&self) -> Option<u16> {
        self.tls.as_ref().map(|(port, _)| *port)
    }

    /// A connection to the router at `to` for requests to `host`: over HTTPS when routers serve it, unless `plain`
    /// (an authority's challenge). Connected before anything is sent, so a router that does not answer yet leaves
    /// the request to be sent later.
    pub(crate) async fn connect(&self, to: IpAddr, host: &str, plain: bool) -> Result<Sender, String> {
        let connecting = async {
            match (&self.tls, plain) {
                (Some((port, connector)), false) => {
                    let name = ServerName::try_from(host.to_owned()).map_err(|e| format!("{host}: {e}"))?;
                    let tcp = tcp(SocketAddr::new(to, *port)).await?;
                    let tls =
                        connector.connect(name, tcp).await.map_err(|e| format!("TLS with {to}: {e}"))?;
                    handshake(tls).await
                }
                _ => handshake(tcp(SocketAddr::new(to, self.plain)).await?).await,
            }
        };
        within(to, connecting).await
    }

    /// A connection over the channel to the router at `to`, which must prove itself with the key `pinned` (a
    /// SubjectPublicKeyInfo) as this one proves itself with its own: on the port routers serve HTTPS on, so only
    /// where they serve it, and only once this router has a key.
    pub(crate) async fn connect_hop(&self, to: IpAddr, pinned: Vec<u8>) -> Result<Sender, String> {
        let (Some((port, _)), Some(hop)) = (&self.tls, &self.hop) else {
            return Err("this router serves no HTTPS, or has no key to prove itself with".to_owned());
        };
        let config = hop.client(pinned).map_err(|e| e.to_string())?;
        let connecting = async {
            let tcp = tcp(SocketAddr::new(to, *port)).await?;
            let name = ServerName::try_from(HOP_NAME).map_err(|e| format!("{HOP_NAME}: {e}"))?;
            let connector = TlsConnector::from(Arc::new(config));
            let tls =
                connector.connect(name, tcp).await.map_err(|e| format!("the channel with {to}: {e}"))?;
            handshake(tls).await
        };
        within(to, connecting).await
    }
}

/// `connecting`, given up once it has taken longer than a router answering would.
async fn within(
    to: IpAddr,
    connecting: impl Future<Output = Result<Sender, String>>,
) -> Result<Sender, String> {
    tokio::time::timeout(CONNECT_WITHIN, connecting)
        .await
        .unwrap_or_else(|_| Err(format!("{to} did not answer within {} seconds", CONNECT_WITHIN.as_secs())))
}

async fn tcp(address: SocketAddr) -> Result<TcpStream, String> {
    crate::serving::connect(address).await.map_err(|e| format!("cannot reach {address}: {e}"))
}

/// HTTP/1.1 over `io`, its connection kept by a task of its own, which lets it switch protocol (a WebSocket).
async fn handshake<T: AsyncRead + AsyncWrite + Send + Unpin + 'static>(io: T) -> Result<Sender, String> {
    let (sender, connection) =
        hyper::client::conn::http1::handshake(TokioIo::new(io)).await.map_err(|e| e.to_string())?;
    // A connection ends when either side closes it: there is nobody to tell.
    tokio::spawn(async move {
        let _closed = connection.with_upgrades().await;
    });
    Ok(sender)
}
