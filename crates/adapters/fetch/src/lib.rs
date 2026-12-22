//! `ImageFetcher` over hyper and rustls (decision 0026): remote images for `/_vercel/image`, fetched only from
//! public addresses; and `UptimeProbe` (decision 0055, `uptime.rs`), production checked from outside the same way;
//! and `CertificateProbe` (decision 0098, `certificates.rs`), a custom domain's certificate checked by a handshake;
//! and `WebhookPoster` (decision 0209, `webhooks.rs`), a Standard Webhooks POST to a public address only; and
//! `Origins` (decision 0154, `origins.rs`), another site a deploy's routes send its visitors' requests on to.
//!
//! The connector's resolver looks each name up once and hands the connector only its public addresses, so
//! the connection goes to an address that was checked: a name that answers differently on a second lookup
//! (DNS rebinding) never gets one. A host written as an address is checked before anything is sent, since
//! the connector does not resolve those. No redirect is followed, the body is cut off at the caller's limit,
//! and the whole fetch has a time limit.

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use http_body_util::{BodyExt, Empty, Limited};
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::connect::dns::Name;
use hyper_util::rt::TokioExecutor;
use weft_domain::{RemoteUrl, is_public};
use weft_ports::{FetchError, ImageFetcher};

/// How long a fetch may take, connecting and reading included.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// What the resolver says of a name with no public address, found again in the connector's error.
const PRIVATE: &str = "resolves only to private or local addresses";

fn allowed(trusted: &[IpAddr], ip: IpAddr) -> bool {
    trusted.contains(&ip) || is_public(ip)
}

/// Resolves names for the connector, keeping only public addresses (and any a test trusts), this server's own among
/// them only when `own`.
#[derive(Debug, Clone)]
struct PublicOnly {
    trusted: Arc<[IpAddr]>,
    own: bool,
}

impl tower_service::Service<Name> for PublicOnly {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), io::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let (trusted, own) = (Arc::clone(&self.trusted), self.own);
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public = found.filter(|a| allowed(&trusted, a.ip()));
            let kept: Vec<SocketAddr> = public.filter(|a| own || !origins::is_this_server(a.ip())).collect();
            if kept.is_empty() {
                return Err(io::Error::new(io::ErrorKind::PermissionDenied, PRIVATE));
            }
            Ok(kept.into_iter())
        })
    }
}

type Connector = hyper_rustls::HttpsConnector<HttpConnector<PublicOnly>>;

/// Fetches over HTTPS (or HTTP) with the system's certificate authorities.
#[derive(Debug, Clone)]
pub struct HttpImages {
    client: Client<Connector, Empty<Bytes>>,
    trusted: Arc<[IpAddr]>,
}

impl HttpImages {
    /// Fetches from public addresses only. What the router uses.
    pub fn new() -> io::Result<Self> {
        Self::trusting(Vec::new())
    }

    /// Lets exactly `trusted` through as well: for tests against a server on this machine.
    pub fn trusting(trusted: Vec<IpAddr>) -> io::Result<Self> {
        let trusted: Arc<[IpAddr]> = trusted.into();
        Ok(Self { client: client(&trusted, TIME_LIMIT)?, trusted })
    }
}

/// A client over HTTPS (or HTTP) with the system's certificate authorities, that connects only to public
/// addresses and `trusted`, giving up on a connection after `connect_within`.
fn client<B>(trusted: &Arc<[IpAddr]>, connect_within: Duration) -> io::Result<Client<Connector, B>>
where
    B: hyper::body::Body + Send + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    client_past(trusted, connect_within, true)
}

/// `client`, which connects to this server's own public addresses only when `own`.
fn client_past<B>(
    trusted: &Arc<[IpAddr]>,
    connect_within: Duration,
    own: bool,
) -> io::Result<Client<Connector, B>>
where
    B: hyper::body::Body + Send + 'static,
    B::Data: Send,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let mut http = HttpConnector::new_with_resolver(PublicOnly { trusted: Arc::clone(trusted), own });
    http.enforce_http(false);
    http.set_connect_timeout(Some(connect_within));
    let https = hyper_rustls::HttpsConnectorBuilder::new()
        .with_provider_and_native_roots(Arc::new(rustls::crypto::ring::default_provider()))?
        .https_or_http()
        .enable_http1()
        .wrap_connector(http);
    Ok(Client::builder(TokioExecutor::new()).build(https))
}

/// Whether the resolver refused the name: somewhere in the error's sources.
fn refused_as_private(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut cause = Some(error);
    while let Some(current) = cause {
        if current.to_string().contains(PRIVATE) {
            return true;
        }
        cause = current.source();
    }
    false
}

impl ImageFetcher for HttpImages {
    async fn fetch(&self, url: &RemoteUrl, limit: usize) -> Result<Vec<u8>, FetchError> {
        let shown = url.to_url();
        if let Ok(ip) = url.host.parse::<IpAddr>()
            && !allowed(&self.trusted, ip)
        {
            return Err(FetchError::Private(url.host.clone()));
        }
        let unreachable = |why: String| FetchError::Unreachable(shown.clone(), why);
        let request = hyper::Request::get(&shown)
            .header(hyper::header::USER_AGENT, "weft-image-optimiser")
            .body(Empty::new())
            .map_err(|e| unreachable(e.to_string()))?;
        let fetched = async {
            let response = self.client.request(request).await.map_err(|e| {
                if refused_as_private(&e) {
                    FetchError::Private(url.host.clone())
                } else {
                    unreachable(e.to_string())
                }
            })?;
            let status = response.status().as_u16();
            if status != 200 {
                return Err(FetchError::Status(shown.clone(), status));
            }
            match Limited::new(response.into_body(), limit).collect().await {
                Ok(body) => Ok(body.to_bytes().to_vec()),
                Err(e) if e.is::<http_body_util::LengthLimitError>() => {
                    Err(FetchError::TooLarge(shown.clone(), limit))
                }
                Err(e) => Err(unreachable(e.to_string())),
            }
        };
        tokio::time::timeout(TIME_LIMIT, fetched)
            .await
            .map_err(|_| unreachable("it took too long".to_owned()))?
    }
}

mod certificates;
mod origins;
mod uptime;
mod webhooks;
pub use certificates::TlsProbe;
pub use origins::{OriginError, Origins};
pub use uptime::HttpProbe;
pub use webhooks::HttpWebhooks;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
