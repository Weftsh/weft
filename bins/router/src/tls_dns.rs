//! DNS pre-flight before an ACME HTTP-01 order (decisions 0018 and 0210): a public name must not burn Let's
//! Encrypt's failed-validation budget while the operator is still pasting the DNS record, or while the name still
//! points at another host (for example Coolify during a zero-downtime cutover). Cloudflare anycast is allowed when
//! the host is behind Cloudflare (decision 0102) or already has a certificate being renewed.

use std::collections::BTreeSet;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;

use weft_domain::cloudflare;

/// Looks up the addresses a host resolves to, for the ACME pre-flight.
pub trait HostDns: Send + Sync {
    /// The A and AAAA addresses `host` resolves to, empty when DNS has none or the lookup fails.
    fn lookup<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>>;

    /// Whether `host` resolves to at least one A or AAAA record.
    fn resolves<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move { !self.lookup(host).await.is_empty() })
    }
}

/// The system's async resolver (`tokio::net::lookup_host`).
#[derive(Debug, Default)]
pub struct SystemDns;

impl HostDns for SystemDns {
    fn lookup<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>> {
        Box::pin(async move {
            match tokio::net::lookup_host((host, 80)).await {
                Ok(addrs) => {
                    let found: BTreeSet<IpAddr> = addrs.map(|addr| addr.ip()).collect();
                    found.into_iter().collect()
                }
                Err(_) => Vec::new(),
            }
        })
    }
}

/// Always reports the host as resolvable at `127.0.0.1`. Harnesses whose hosts are not in public DNS
/// (`shop.example.com`) use this so ACME behaviour stays what they test.
#[derive(Debug, Default)]
pub struct AlwaysResolves;

impl HostDns for AlwaysResolves {
    fn lookup<'a>(&'a self, _: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>> {
        Box::pin(async { vec![IpAddr::from([127, 0, 0, 1])] })
    }
}

/// Answer flips for DNS pre-flight gate tests: no addresses, then a chosen set.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct SwitchableDns {
    addresses: std::sync::Mutex<Vec<IpAddr>>,
    asked: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
impl SwitchableDns {
    pub(crate) fn new(ready: bool) -> std::sync::Arc<Self> {
        let addresses = if ready { vec![IpAddr::from([203, 0, 113, 10])] } else { Vec::new() };
        std::sync::Arc::new(Self {
            addresses: std::sync::Mutex::new(addresses),
            asked: std::sync::atomic::AtomicUsize::default(),
        })
    }

    pub(crate) fn pointing_at(addresses: &[IpAddr]) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            addresses: std::sync::Mutex::new(addresses.to_vec()),
            asked: std::sync::atomic::AtomicUsize::default(),
        })
    }

    pub(crate) fn set_ready(&self, ready: bool) {
        *self.addresses.lock().unwrap_or_else(std::sync::PoisonError::into_inner) =
            if ready { vec![IpAddr::from([203, 0, 113, 10])] } else { Vec::new() };
    }

    pub(crate) fn set_addresses(&self, addresses: &[IpAddr]) {
        *self.addresses.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = addresses.to_vec();
    }

    pub(crate) fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
impl HostDns for SwitchableDns {
    fn lookup<'a>(&'a self, _: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>> {
        Box::pin(async move {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.addresses.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
        })
    }
}

#[cfg(test)]
impl HostDns for std::sync::Arc<SwitchableDns> {
    fn lookup<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = Vec<IpAddr>> + Send + 'a>> {
        HostDns::lookup(self.as_ref(), host)
    }
}

/// Whether any of `resolved` is among `reachable` (this router's public addresses).
pub(crate) fn points_here(resolved: &[IpAddr], reachable: &BTreeSet<IpAddr>) -> bool {
    !reachable.is_empty() && resolved.iter().any(|address| reachable.contains(address))
}

/// Whether every resolved address is a Cloudflare anycast IP (decision 0102).
pub(crate) fn only_cloudflare(resolved: &[IpAddr]) -> bool {
    !resolved.is_empty() && resolved.iter().all(|address| cloudflare::is_cloudflare(*address))
}

/// Whether DNS is ready for an ACME HTTP-01 order: the name points here, or exclusively at Cloudflare when
/// that is allowed for this host (firewall or renewal of an already-loaded certificate).
pub(crate) fn dns_ready(resolved: &[IpAddr], reachable: &BTreeSet<IpAddr>, cloudflare_ok: bool) -> bool {
    if reachable.is_empty() {
        return !resolved.is_empty();
    }
    points_here(resolved, reachable) || (cloudflare_ok && only_cloudflare(resolved))
}

/// Words for a DNS wait: no record yet, or still pointing elsewhere.
pub(crate) fn waiting_reason(
    host: &str,
    resolved: &[IpAddr],
    reachable: &BTreeSet<IpAddr>,
    wait: &str,
) -> String {
    if resolved.is_empty() {
        return format!(
            "{host}: waiting for DNS to resolve before asking the authority; trying again in {wait}"
        );
    }
    if reachable.is_empty() {
        return format!(
            "{host}: waiting for DNS to resolve before asking the authority; trying again in {wait}"
        );
    }
    format!(
        "{host}: waiting for DNS to point here before asking the authority (resolves to {}; expected {}); \
         trying again in {wait}",
        joined(resolved.iter().copied()),
        joined(reachable.iter().copied())
    )
}

fn joined(addresses: impl IntoIterator<Item = IpAddr>) -> String {
    addresses.into_iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")
}
