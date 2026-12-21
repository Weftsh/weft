//! Looking a host up before an ACME HTTP-01 order (decisions 0018 and 0210): a public name must not burn Let's
//! Encrypt's failed-validation budget while the operator is still pasting the DNS record, or while the name still
//! points at another host (for example Coolify during a zero-downtime cutover). What the addresses say of where a host
//! leads is judged in the domain (`weft_domain::certificate_orders`), which lets DNS delay an order and never forbid it.

use std::collections::BTreeSet;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;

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
