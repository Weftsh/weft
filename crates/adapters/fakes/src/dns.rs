use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::Zone;
use weft_ports::{Dns, DnsError};

use crate::lock;

/// DNS held in memory: what was published, by name. `fail` makes every call fail, as a provider that is down;
/// `refuse` makes it refuse one name, as a provider does a name its owner holds.
#[derive(Debug, Default)]
pub struct MemoryDns {
    zone: Mutex<Zone>,
    failing: AtomicBool,
    refused: Mutex<BTreeSet<String>>,
}

impl MemoryDns {
    /// Makes every later change to `name` refused.
    pub fn refuse(&self, name: &str) {
        lock(&self.refused).insert(name.to_owned());
    }

    /// Makes every later call fail (`true`), or work again (`false`).
    pub fn fail(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// The addresses `name` points at, sorted; none if it is not published.
    pub fn addresses(&self, name: &str) -> Vec<IpAddr> {
        lock(&self.zone).get(name).map(|a| a.iter().copied().collect()).unwrap_or_default()
    }

    fn up(&self) -> Result<(), DnsError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(DnsError::Unavailable("the fake DNS was told to fail".to_owned()));
        }
        Ok(())
    }
}

impl Dns for MemoryDns {
    async fn published(&self) -> Result<Zone, DnsError> {
        self.up()?;
        Ok(lock(&self.zone).clone())
    }

    async fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        self.up()?;
        if lock(&self.refused).contains(name) {
            return Err(DnsError::Refused(format!("{name} is its owner's")));
        }
        let mut zone = lock(&self.zone);
        if addresses.is_empty() {
            zone.remove(name);
        } else {
            zone.insert(name.to_owned(), addresses.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::dns_contract!((MemoryDns::default(), ()));
}
