//! Holding a bucket's endpoint to the addresses a rule accepts (`S3Store::only_to`, decision 0111).

use std::fmt;
use std::net::IpAddr;

use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;

/// Resolves as the system does, then keeps only the addresses `allowed` accepts.
pub(crate) struct Only {
    pub(crate) allowed: fn(IpAddr) -> bool,
}

impl fmt::Debug for Only {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Only")
    }
}

impl Resolver for Only {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut kept = self.empty();
        for address in DefaultResolver::default().resolve(uri, config, timeout)?.iter() {
            if (self.allowed)(address.ip()) && kept.try_push(*address).is_err() {
                break;
            }
        }
        if kept.is_empty() {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "the endpoint is not at a public address",
            )));
        }
        Ok(kept)
    }
}
