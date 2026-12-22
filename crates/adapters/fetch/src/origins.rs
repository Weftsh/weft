//! Another site a deploy sends its visitors' requests on to (decision 0154): what a rewrite's destination, or a build
//! output route's, names by a whole `http` or `https` address. The site is asked over the same public-only client as
//! remote images, once for each name it has, and its answer streamed back. Two things more are held here, as whoever
//! the site is asked for is not on this server, where the router that asks for them is. An address of this server's own
//! is asked only where its router serves visitors, so an app may lead to another beside it by its name, and never at
//! any other port, which this server alone may reach (decision 0076). And no name, value or path of a request is in
//! what a failure says of itself, since a project's variable may have filled them.

use std::error::Error;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use hyper::body::{Body, Bytes, Incoming};
use hyper::header::{HOST, HeaderValue};
use hyper::{Request, Response, Uri};
use hyper_util::client::legacy::Client;
use weft_domain::RemoteUrl;

use crate::{Connector, allowed, client_past, refused_as_private};

/// How long a site has to take a connection, TLS included.
const CONNECT_WITHIN: Duration = Duration::from_secs(10);

/// How long a site has to begin its answer, from when it is asked: as long as Vercel gives one. What it then sends
/// takes as long as it takes.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);

/// Why a site was not asked, or did not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OriginError {
    /// It stands at no public address, or at one of this server's own where its router does not serve.
    #[error("it stands at a private address, or at one of this server's own that serves no visitors")]
    NotPublic,
    #[error("{0}")]
    Unreachable(&'static str),
    #[error("it took too long to begin its answer")]
    TooLate,
}

/// Asks other sites for requests with a body of `B`.
#[derive(Debug)]
pub struct Origins<B> {
    /// For the ports this server's router serves on, where its own addresses are asked too.
    doors: Client<Connector, B>,
    /// For every other port.
    away: Client<Connector, B>,
    served_on: Arc<[u16]>,
    trusted: Arc<[IpAddr]>,
    answer_within: Duration,
}

impl<B> Origins<B>
where
    B: Body<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<Box<dyn Error + Send + Sync>>,
{
    /// Asks sites at public addresses only. `served_on`: the ports this server's router takes visitors on.
    pub fn new(served_on: Vec<u16>) -> io::Result<Self> {
        Self::trusting(Vec::new(), served_on)
    }

    /// Takes exactly `trusted` for public as well: for tests against a server on this machine.
    pub fn trusting(trusted: Vec<IpAddr>, served_on: Vec<u16>) -> io::Result<Self> {
        let trusted: Arc<[IpAddr]> = trusted.into();
        Ok(Self {
            doors: client_past(&trusted, CONNECT_WITHIN, true)?,
            away: client_past(&trusted, CONNECT_WITHIN, false)?,
            served_on: served_on.into(),
            trusted,
            answer_within: ANSWER_WITHIN,
        })
    }

    /// Gives a site `limit` to begin its answer.
    #[must_use]
    pub fn answering_within(mut self, limit: Duration) -> Self {
        self.answer_within = limit;
        self
    }

    /// What the site at `url`'s scheme, host and port answers `request`, which names its path and query alone, and
    /// goes there under that site's own `Host`.
    pub async fn ask(
        &self,
        url: &RemoteUrl,
        mut request: Request<B>,
    ) -> Result<Response<Incoming>, OriginError> {
        let port = url.port.unwrap_or(if url.scheme == "https" { 443 } else { 80 });
        let door = self.served_on.contains(&port);
        // The connector resolves no host that is an address already, so it is judged here.
        if let Ok(ip) = url.host.parse::<IpAddr>()
            && !(allowed(&self.trusted, ip) && (door || !is_this_server(ip)))
        {
            return Err(OriginError::NotPublic);
        }
        let authority = url.port.map_or_else(|| url.host.clone(), |port| format!("{}:{port}", url.host));
        let unwritable = OriginError::Unreachable("its address cannot be written in a request");
        let host = HeaderValue::try_from(&authority).map_err(|_| unwritable)?;
        let asked = request.uri().path_and_query().map_or("/", |asked| asked.as_str()).to_owned();
        let uri =
            Uri::builder().scheme(url.scheme.as_str()).authority(authority).path_and_query(asked).build();
        *request.uri_mut() = uri.map_err(|_| unwritable)?;
        request.headers_mut().insert(HOST, host);
        let client = if door { &self.doors } else { &self.away };
        match tokio::time::timeout(self.answer_within, client.request(request)).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(error)) if refused_as_private(&error) => Err(OriginError::NotPublic),
            Ok(Err(error)) => Err(OriginError::Unreachable(why(&error))),
            Err(_) => Err(OriginError::TooLate),
        }
    }
}

/// Whether `ip` is an address of this server's own: what is sent there is sent from there. Nothing is sent to see it.
pub(crate) fn is_this_server(ip: IpAddr) -> bool {
    let any: IpAddr = if ip.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { Ipv6Addr::UNSPECIFIED.into() };
    let from = UdpSocket::bind((any, 0)).and_then(|socket| {
        socket.connect((ip, 9))?;
        socket.local_addr()
    });
    from.is_ok_and(|from| from.ip() == ip)
}

/// Why a site was not reached, in words that name nothing the request holds: a certificate's error names the host.
fn why(error: &(dyn Error + 'static)) -> &'static str {
    let causes = || std::iter::successors(Some(error), |&error| error.source());
    if causes().any(|cause| cause.to_string().contains("dns error")) {
        return "its name was not found";
    }
    let io = causes().find_map(|cause| cause.downcast_ref::<io::Error>());
    match io {
        Some(io) if io.get_ref().is_some_and(|inner| inner.is::<rustls::Error>()) => {
            "its certificate was refused, or it does not speak TLS"
        }
        Some(io) => match io.kind() {
            io::ErrorKind::ConnectionRefused => "it refused the connection",
            io::ErrorKind::TimedOut => "it did not take the connection in time",
            io::ErrorKind::HostUnreachable | io::ErrorKind::NetworkUnreachable => {
                "nothing leads to its address"
            }
            _ => "the connection to it was lost",
        },
        None => "it did not answer as HTTP says to",
    }
}

#[cfg(test)]
#[path = "origins_tests.rs"]
mod tests;
