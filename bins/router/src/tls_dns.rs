//! DNS pre-flight before an ACME HTTP-01 order (decision 0018): a public name with no A/AAAA yet must not
//! burn Let's Encrypt's failed-validation budget while the operator is still pasting the DNS record.

use std::future::Future;
use std::pin::Pin;

/// Looks up whether a host has any address a visitor (or the authority) could reach.
pub trait HostDns: Send + Sync {
    /// Whether `host` resolves to at least one A or AAAA record.
    fn resolves<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>>;
}

/// The system's async resolver (`tokio::net::lookup_host`).
#[derive(Debug, Default)]
pub struct SystemDns;

impl HostDns for SystemDns {
    fn resolves<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move {
            match tokio::net::lookup_host((host, 80)).await {
                Ok(mut addrs) => addrs.next().is_some(),
                Err(_) => false,
            }
        })
    }
}

/// Always reports the host as resolvable. Harnesses whose hosts are not in public DNS (`shop.example.com`)
/// use this so ACME behaviour stays what they test.
#[derive(Debug, Default)]
pub struct AlwaysResolves;

impl HostDns for AlwaysResolves {
    fn resolves<'a>(&'a self, _: &'a str) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async { true })
    }
}

/// Answer flips for DNS pre-flight gate tests.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct SwitchableDns {
    ready: std::sync::atomic::AtomicBool,
    asked: std::sync::atomic::AtomicUsize,
}

#[cfg(test)]
impl SwitchableDns {
    pub(crate) fn new(ready: bool) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            ready: std::sync::atomic::AtomicBool::new(ready),
            asked: std::sync::atomic::AtomicUsize::default(),
        })
    }

    pub(crate) fn set_ready(&self, ready: bool) {
        self.ready.store(ready, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
impl HostDns for SwitchableDns {
    fn resolves<'a>(&'a self, _: &'a str) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.ready.load(std::sync::atomic::Ordering::SeqCst)
        })
    }
}

#[cfg(test)]
impl HostDns for std::sync::Arc<SwitchableDns> {
    fn resolves<'a>(&'a self, host: &'a str) -> Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        HostDns::resolves(self.as_ref(), host)
    }
}
