use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::{Challenges, Zone, is_challenge_name, is_challenge_value};
use weft_ports::{Allowance, Dns, DnsError, DnsListing};

use crate::lock;

/// DNS held in memory: what was published, by name. `fail` makes every call fail, as a provider that is down;
/// `refuse` makes it refuse one name, as a provider does a name its owner holds, until `accept`.
#[derive(Debug, Default)]
pub struct MemoryDns {
    zone: Mutex<Zone>,
    challenges: Mutex<Challenges>,
    failing: AtomicBool,
    refused: Mutex<BTreeSet<String>>,
}

impl MemoryDns {
    /// Makes every later change to `name` refused.
    pub fn refuse(&self, name: &str) {
        lock(&self.refused).insert(name.to_owned());
    }

    /// Makes every later change to `name` taken again.
    pub fn accept(&self, name: &str) {
        lock(&self.refused).remove(name);
    }

    /// Makes every later call fail (`true`), or work again (`false`).
    pub fn fail(&self, failing: bool) {
        self.failing.store(failing, Ordering::SeqCst);
    }

    /// The addresses `name` points at, sorted; none if it is not published.
    pub fn addresses(&self, name: &str) -> Vec<IpAddr> {
        lock(&self.zone).get(name).map(|a| a.iter().copied().collect()).unwrap_or_default()
    }

    /// The values published at the challenge name `name`, sorted; none if it has none.
    pub fn challenge_values(&self, name: &str) -> Vec<String> {
        lock(&self.challenges).get(name).map(|v| v.iter().cloned().collect()).unwrap_or_default()
    }

    /// The name and value as a challenge, or the refusal a publisher gives what is not one.
    fn challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.up()?;
        if lock(&self.refused).contains(name) {
            return Err(DnsError::Refused(format!("{name} is its owner's")));
        }
        match is_challenge_name(name) && is_challenge_value(value) {
            true => Ok(()),
            false => Err(DnsError::Refused(format!("{name} {value:?} is not a DNS-01 challenge"))),
        }
    }

    fn up(&self) -> Result<(), DnsError> {
        if self.failing.load(Ordering::SeqCst) {
            return Err(DnsError::Unavailable("the fake DNS was told to fail".to_owned()));
        }
        Ok(())
    }
}

impl Dns for MemoryDns {
    const ALLOWANCE: Option<Allowance> = None;

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        self.up()?;
        let (names, challenges) = (lock(&self.zone).clone(), lock(&self.challenges).clone());
        Ok(DnsListing { names, challenges, calls: 0 })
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

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.challenge(name, value)?;
        lock(&self.challenges).entry(name.to_owned()).or_default().insert(value.to_owned());
        Ok(())
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.challenge(name, value)?;
        let mut challenges = lock(&self.challenges);
        if let Some(values) = challenges.get_mut(name) {
            values.remove(value);
            if values.is_empty() {
                challenges.remove(name);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::dns_contract!((weft_testkit::dns::Domain::stand_in(MemoryDns::default()), ()));
}
