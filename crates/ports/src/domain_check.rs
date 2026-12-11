//! What checking a custom domain from outside needs (decision 0098): DNS asked as a visitor's resolver asks it, and
//! HTTPS asked of production's address with the domain as its name, as a browser asks it.

use std::future::Future;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::Resolved;

/// Asks DNS about a domain, as a visitor's stub resolver does.
///
/// - The answer keeps the names the domain is an alias of, in the order DNS followed them (its CNAME first), and
///   the addresses at the end of them, IPv4 and IPv6.
/// - A domain DNS has no record for (no such name, or no address for it) is `Ok` with neither.
/// - `Err` says, in a few words, why DNS gave no answer either way: it failed, refused or did not answer in time.
/// - It answers within a few seconds, whatever DNS does.
///
/// `txt` asks for a name's TXT records, as a domain's proof of who owns it is asked (decision 0182): each record's
/// strings joined as one value, in no set order, at the end of any aliases; none for a name DNS holds no TXT record
/// for; `Err` as for `resolve`.
pub trait DomainResolver: Send + Sync {
    fn resolve(&self, domain: &str) -> impl Future<Output = Result<Resolved, String>> + Send;

    fn txt(&self, name: &str) -> impl Future<Output = Result<Vec<String>, String>> + Send;
}

/// Asks HTTPS at `address`, with `domain` as the name it asks for (its SNI), whether it answers with a certificate
/// valid for `domain` from an authority browsers trust: `Ok` when it does; `Err` says why not, in a few words
/// (nothing answered, the certificate is for another name, no trusted authority signed it, it has expired). It
/// connects only to `address`, never to wherever `domain` resolves, and answers within a few seconds.
pub trait CertificateProbe: Send + Sync {
    fn check(&self, domain: &str, address: IpAddr) -> impl Future<Output = Result<(), String>> + Send;
}

/// A shared resolver is a resolver, so a test can change what DNS answers while the control plane holds it.
impl<T: DomainResolver + ?Sized> DomainResolver for std::sync::Arc<T> {
    fn resolve(&self, domain: &str) -> impl Future<Output = Result<Resolved, String>> + Send {
        (**self).resolve(domain)
    }

    fn txt(&self, name: &str) -> impl Future<Output = Result<Vec<String>, String>> + Send {
        (**self).txt(name)
    }
}

/// A shared probe is a probe, for the same reason.
impl<T: CertificateProbe + ?Sized> CertificateProbe for std::sync::Arc<T> {
    fn check(&self, domain: &str, address: IpAddr) -> impl Future<Output = Result<(), String>> + Send {
        (**self).check(domain, address)
    }
}
