//! Certificates for the hosts a server answers, issued on that server (decision 0018): the router proves it
//! controls a host by answering the authority's HTTP-01 challenge for it, and the previews wildcard by a DNS-01
//! value the control plane publishes for it (decision 0101).

use std::future::Future;
use std::pin::Pin;

use weft_domain::Timestamp;

/// A certificate and the key it was issued for.
#[derive(Clone, PartialEq, Eq)]
pub struct IssuedCertificate {
    /// The certificate and its chain, leaf first, in PEM.
    pub chain_pem: String,
    /// The private key, in PEM. Never shown, and kept readable by the router alone.
    pub key_pem: String,
    /// When it stops being valid.
    pub not_after: Timestamp,
}

impl std::fmt::Debug for IssuedCertificate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IssuedCertificate").field("not_after", &self.not_after).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CertError {
    /// The authority could not confirm the host is this server's: its DNS points elsewhere, or port 80 is
    /// not reachable.
    #[error("the certificate authority could not confirm {host} is served here: {detail}")]
    Refused { host: String, detail: String },
    #[error("the certificate authority is unavailable: {0}")]
    Unavailable(String),
}

/// Where a server answers HTTP-01 challenges: `http://<host>/.well-known/acme-challenge/<token>` gives
/// the key authorization put for that token.
pub trait Http01: Send + Sync {
    fn put(&self, token: &str, key_authorization: &str);

    fn remove(&self, token: &str);

    /// What the server answers for `token`, if anything.
    fn answer(&self, token: &str) -> Option<String>;
}

/// A future a `Dns01` gives back: boxed, so a router can hold any of them behind a reference.
pub type Publishing<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Where DNS-01 values are published (decision 0101): a TXT value at `_acme-challenge.<domain>`, beside any other
/// server's value there, put up by whoever publishes the domain's names, never by the server itself.
pub trait Dns01: Send + Sync {
    /// Publishes `value` at `name`, returning once an authority asking DNS finds it there.
    fn publish<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, Result<(), CertError>>;

    /// Takes `value` back out of `name`, leaving every other value there. What cannot be taken back now runs out
    /// with its lease.
    fn take_back<'a>(&'a self, name: &'a str, value: &'a str) -> Publishing<'a, ()>;
}

/// Issues certificates.
///
/// - `issue` gets a certificate for `host`, answering the authority's challenge through `http01` and
///   removing every token it put once it is done, however it ends.
/// - A host whose challenge goes unanswered is `Refused`.
/// - `issue_wildcard` gets one for `*.<domain>`, publishing the authority's DNS-01 value at
///   `_acme-challenge.<domain>` through `dns01` and taking it back once done, however it ends. A value that
///   cannot be published, or that the authority does not find there, is `Refused`, or `Unavailable` as `dns01`
///   says.
pub trait CertificateAuthority: Send + Sync {
    fn issue(
        &self,
        host: &str,
        http01: &dyn Http01,
    ) -> impl Future<Output = Result<IssuedCertificate, CertError>> + Send;

    fn issue_wildcard(
        &self,
        domain: &str,
        dns01: &dyn Dns01,
    ) -> impl Future<Output = Result<IssuedCertificate, CertError>> + Send;
}

/// A shared authority: what the router and a test can both hold.
impl<T: CertificateAuthority + ?Sized> CertificateAuthority for std::sync::Arc<T> {
    fn issue(
        &self,
        host: &str,
        http01: &dyn Http01,
    ) -> impl Future<Output = Result<IssuedCertificate, CertError>> + Send {
        (**self).issue(host, http01)
    }

    fn issue_wildcard(
        &self,
        domain: &str,
        dns01: &dyn Dns01,
    ) -> impl Future<Output = Result<IssuedCertificate, CertError>> + Send {
        (**self).issue_wildcard(domain, dns01)
    }
}
