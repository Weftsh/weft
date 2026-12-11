//! `UptimeProbe` over hyper and rustls (decision 0055): production checked from outside, as a visitor's browser
//! reaches it, reading only the answer's head and following no redirect. Only public addresses are connected to,
//! as for remote images, so no project's name can turn a check on the control plane's own network. An operator
//! running everything on one machine sends every check to one address instead (`via`), with production's name as
//! its host, as `curl --resolve` would.

use std::error::Error;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use http_body_util::Empty;
use hyper::body::Bytes;
use hyper::header::{HOST, USER_AGENT};
use hyper_util::client::legacy::Client;
use weft_domain::{CHECK_TIMEOUT, Found, UPTIME_USER_AGENT};
use weft_ports::UptimeProbe;

use crate::{Connector, allowed, client, refused_as_private};

#[derive(Debug, Clone)]
pub struct HttpProbe {
    client: Client<Connector, Empty<Bytes>>,
    trusted: Arc<[IpAddr]>,
    /// Where every check is sent instead (`http://<address>:<port>`), if anywhere.
    via: Option<String>,
    within: Duration,
}

impl HttpProbe {
    /// Checks public addresses only, waiting `CHECK_TIMEOUT` for an answer. What the control plane uses.
    pub fn new() -> io::Result<Self> {
        Self::trusting(Vec::new(), CHECK_TIMEOUT)
    }

    /// Lets exactly `trusted` through as well, and waits `within` for an answer: for tests on this machine.
    pub fn trusting(trusted: Vec<IpAddr>, within: Duration) -> io::Result<Self> {
        let trusted: Arc<[IpAddr]> = trusted.into();
        Ok(Self { client: client(&trusted, within)?, trusted, via: None, within })
    }

    /// Sends every check to `via` (`http://<address>:<port>`, `WEFT_UPTIME_VIA`), with production's name as its
    /// host: for an operator whose control plane and server share one machine. That address is trusted.
    pub fn via(via: &str) -> Result<Self, String> {
        let wrong = || format!("WEFT_UPTIME_VIA is http://<address>:<port>, not {via}");
        let uri: hyper::Uri = via.parse().map_err(|_| wrong())?;
        let address = uri.host().map(|host| host.trim_matches(['[', ']']).parse::<IpAddr>());
        let (Some(Ok(address)), Some(authority)) = (address, uri.authority()) else { return Err(wrong()) };
        if uri.scheme_str() != Some("http") {
            return Err(wrong());
        }
        let mut probe = Self::trusting(vec![address], CHECK_TIMEOUT).map_err(|e| e.to_string())?;
        probe.via = Some(format!("http://{authority}"));
        Ok(probe)
    }

    /// The same probe, trusting the same addresses, but asking each URL at its own address: for servers' routers,
    /// asked at the addresses their agents gave (decision 0177), where `via` would send every request to one.
    #[must_use]
    pub fn direct(&self) -> Self {
        Self { via: None, ..self.clone() }
    }
}

/// Why a request had no answer, in a few words: the innermost cause says it best.
fn why(error: &hyper_util::client::legacy::Error) -> String {
    if refused_as_private(error) {
        return "its name resolves only to private or local addresses".to_owned();
    }
    let mut inner: &dyn Error = error;
    while let Some(next) = inner.source() {
        inner = next;
    }
    if error.is_connect() { format!("could not connect: {inner}") } else { inner.to_string() }
}

fn seconds(within: Duration) -> String {
    match within.as_secs() {
        1 => "1 second".to_owned(),
        n => format!("{n} seconds"),
    }
}

impl UptimeProbe for HttpProbe {
    async fn check(&self, url: &str) -> Found {
        let started = Instant::now();
        let failed = |why: String| Found::Failed {
            why,
            took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        };
        let Ok(uri) = url.parse::<hyper::Uri>() else { return failed(format!("{url} is not an address")) };
        let (Some(host), Some(authority)) = (uri.host(), uri.authority()) else {
            return failed(format!("{url} names no host"));
        };
        if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>()
            && !allowed(&self.trusted, ip)
            && self.via.is_none()
        {
            return failed(format!("{host} is a private or local address"));
        }
        let path = uri.path_and_query().map_or("/", |p| p.as_str());
        let target = self.via.as_ref().map_or_else(|| url.to_owned(), |via| format!("{via}{path}"));
        let request = hyper::Request::get(target)
            .header(USER_AGENT, UPTIME_USER_AGENT)
            .header(HOST, authority.as_str())
            .body(Empty::new());
        let request = match request {
            Ok(request) => request,
            Err(error) => return failed(error.to_string()),
        };
        match tokio::time::timeout(self.within, self.client.request(request)).await {
            Err(_) => failed(format!("no answer within {}", seconds(self.within))),
            Ok(Err(error)) => failed(why(&error)),
            Ok(Ok(head)) => Found::Answered {
                status: head.status().as_u16(),
                took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            },
        }
    }
}

#[cfg(test)]
#[path = "uptime_tests.rs"]
mod tests;
