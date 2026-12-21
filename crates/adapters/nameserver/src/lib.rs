//! `weft-adapter-nameserver`: `Dns` as Weft's own name server (decision 0050). The control plane holds the
//! zone in memory and answers for Weft's domains over UDP and TCP, so a Weft with no DNS provider still gives
//! every app a name that resolves: the operator points the domains' NS records at the control planes. Each
//! control plane keeps its own copy of the zone, brought to where apps run by its own reconcile loop.
//!
//! It also asks DNS as a stub resolver does (`StubResolver`, decision 0098), to check a custom domain from outside.
//!
//! hickory-proto reads and writes DNS messages; the sockets and what is answered are here.

mod answer;
mod authority;
mod client;
mod resolver;
mod seldom;
mod serve;

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use weft_domain::{Challenges, Zone, is_challenge_name, is_challenge_value};
use weft_ports::{Allowance, Dns, DnsError, DnsListing};

pub use authority::{Authority, AuthorityError};
pub use client::{Answered, ask, ask_txt};
pub use resolver::StubResolver;
pub use serve::{Answers, Serving};

use answer::{Snapshot, Transport};

/// The zone and what it is the authority for. Clones share one zone.
#[derive(Debug, Clone)]
pub struct NameServer {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    authority: Authority,
    zone: RwLock<Zone>,
    /// Read after `zone` by every answer, and written alone.
    challenges: RwLock<Challenges>,
    /// Moves with every change, for the SOA.
    serial: AtomicU32,
}

impl NameServer {
    /// A name server for `authority`'s domains with nothing in its zone yet.
    pub fn new(authority: Authority) -> Self {
        let inner = Inner {
            authority,
            zone: RwLock::default(),
            challenges: RwLock::default(),
            serial: AtomicU32::new(1),
        };
        Self { inner: Arc::new(inner) }
    }

    /// What goes back to whoever a datagram holding `request` says it is from, or nothing. The name server's fuzz
    /// target holds it: anyone may write another's address there, so no query gets back more than it should.
    pub fn answer_datagram(&self, request: &[u8]) -> Option<Vec<u8>> {
        self.answer(request, Transport::Udp)
    }

    fn answer(&self, request: &[u8], transport: Transport) -> Option<Vec<u8>> {
        let zone = self.inner.zone.read().unwrap_or_else(PoisonError::into_inner);
        let challenges = self.inner.challenges.read().unwrap_or_else(PoisonError::into_inner);
        let serial = self.inner.serial.load(Ordering::SeqCst);
        let snapshot = Snapshot { zone: &zone, challenges: &challenges, serial };
        answer::answer(request, &self.inner.authority, &snapshot, transport)
    }

    /// Changes the values at a challenge name with `change`, which says whether it changed anything; refuses a
    /// name this server would never be asked for, and anything that is not a challenge.
    fn change_challenge(
        &self,
        name: &str,
        value: &str,
        change: impl FnOnce(&mut Challenges) -> bool,
    ) -> Result<(), DnsError> {
        let ours = self.inner.authority.domain_of(name).is_some();
        if !(ours && is_challenge_name(name) && is_challenge_value(value)) {
            return Err(DnsError::Refused(format!(
                "{name} {value:?} is not a DNS-01 challenge under a domain this server answers for"
            )));
        }
        if change(&mut self.inner.challenges.write().unwrap_or_else(PoisonError::into_inner)) {
            self.inner.serial.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

impl Dns for NameServer {
    /// Its own, asked of nobody.
    const ALLOWANCE: Option<Allowance> = None;

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        let names = self.inner.zone.read().unwrap_or_else(PoisonError::into_inner).clone();
        let challenges = self.inner.challenges.read().unwrap_or_else(PoisonError::into_inner).clone();
        Ok(DnsListing { names, challenges, calls: 0 })
    }

    /// Refuses a name outside the domains it answers for: it would never be asked for one.
    async fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        let name = authority::lowercase(name);
        if self.inner.authority.domain_of(&name).is_none_or(|domain| domain.text == name) {
            return Err(DnsError::Refused(format!(
                "{name} is not a name in a domain this server answers for"
            )));
        }
        let mut zone = self.inner.zone.write().unwrap_or_else(PoisonError::into_inner);
        let changed = if addresses.is_empty() {
            zone.remove(&name).is_some()
        } else {
            zone.insert(name, addresses.clone()).as_ref() != Some(addresses)
        };
        if changed {
            self.inner.serial.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.change_challenge(name, value, |challenges| {
            challenges.entry(name.to_owned()).or_default().insert(value.to_owned())
        })
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.change_challenge(name, value, |challenges| {
            let Some(values) = challenges.get_mut(name) else { return false };
            let removed = values.remove(value);
            if values.is_empty() {
                challenges.remove(name);
            }
            removed
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weft_test() -> NameServer {
        NameServer::new(Authority::new(&["weft.test"], &["ns1.example.net"]).unwrap())
    }

    weft_testkit::dns_contract!((weft_testkit::dns::Domain::stand_in(weft_test()), ()));

    #[test]
    fn refuses_to_publish_a_name_it_would_never_be_asked_for() {
        let server = weft_test();
        let at = BTreeSet::from(["198.51.100.7".parse().unwrap()]);
        for name in ["shop.example.com", "weft.test", "notweft.test"] {
            let refused = weft_testkit::block_on(server.publish(name, &at));
            assert!(matches!(refused, Err(DnsError::Refused(_))), "{name}");
        }
        assert!(weft_testkit::block_on(server.published()).unwrap().is_empty());
    }

    #[test]
    fn moves_the_serial_only_when_the_zone_changes() {
        let server = weft_test();
        let at = BTreeSet::from(["198.51.100.7".parse().unwrap()]);
        let serial = || server.inner.serial.load(Ordering::SeqCst);
        weft_testkit::block_on(server.publish("Shop.weft.test.", &at)).unwrap();
        assert_eq!(serial(), 2);
        weft_testkit::block_on(server.publish("shop.weft.test", &at)).unwrap();
        weft_testkit::block_on(server.publish("gone.weft.test", &BTreeSet::new())).unwrap();
        assert_eq!(serial(), 2, "the same addresses, and a removal of nothing, change nothing");
        assert_eq!(
            weft_testkit::block_on(server.published()).unwrap().into_keys().collect::<Vec<_>>(),
            ["shop.weft.test"]
        );
    }
}
