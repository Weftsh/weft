//! Custom domains checked from outside, in memory (decision 0098): DNS as a test sets it, and the certificates HTTPS
//! answers with at each address.

use std::collections::BTreeMap;
use std::sync::Mutex;

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::Resolved;
use weft_ports::{CertificateProbe, DomainResolver};

use crate::lock;

/// DNS in memory: each name answers what a test set, and DNS holds no record for any other.
#[derive(Debug, Default)]
pub struct MemoryResolver {
    answers: Mutex<BTreeMap<String, Result<Resolved, String>>>,
    txt: Mutex<BTreeMap<String, Vec<String>>>,
    asked: Mutex<Vec<String>>,
}

impl MemoryResolver {
    /// From now on, DNS answers `resolved` for `name`.
    pub fn answer(&self, name: &str, resolved: Resolved) {
        lock(&self.answers).insert(key(name), Ok(resolved));
    }

    /// From now on, DNS holds `values` as `name`'s TXT records (none forgets them).
    pub fn answer_txt(&self, name: &str, values: &[&str]) {
        let values: Vec<String> = values.iter().map(|value| (*value).to_owned()).collect();
        lock(&self.txt).insert(key(name), values);
    }

    /// From now on, DNS gives no answer either way for `name`, for `why`, whatever is asked of it.
    pub fn fail(&self, name: &str, why: &str) {
        lock(&self.answers).insert(key(name), Err(why.to_owned()));
    }

    /// DNS forgets what it held for `name`.
    pub fn forget(&self, name: &str) {
        lock(&self.answers).remove(&key(name));
    }

    /// Every name asked, in order.
    pub fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

fn key(name: &str) -> String {
    name.trim_end_matches('.').to_ascii_lowercase()
}

impl DomainResolver for MemoryResolver {
    async fn resolve(&self, domain: &str) -> Result<Resolved, String> {
        lock(&self.asked).push(key(domain));
        lock(&self.answers).get(&key(domain)).cloned().unwrap_or_else(|| Ok(Resolved::default()))
    }

    async fn txt(&self, name: &str) -> Result<Vec<String>, String> {
        lock(&self.asked).push(key(name));
        if let Some(Err(why)) = lock(&self.answers).get(&key(name)) {
            return Err(why.clone());
        }
        Ok(lock(&self.txt).get(&key(name)).cloned().unwrap_or_default())
    }
}

/// What HTTPS at an address answers with.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Served {
    /// A certificate a trusted authority signed, for these names (`*.` covering one label).
    Trusted(Vec<String>),
    /// A certificate no trusted authority signed.
    Untrusted,
}

/// HTTPS in memory: the certificates a test says each address serves, and nothing answering anywhere else.
#[derive(Debug, Default)]
pub struct MemoryCertificates {
    served: Mutex<BTreeMap<IpAddr, Served>>,
    asked: Mutex<Vec<(String, IpAddr)>>,
}

impl MemoryCertificates {
    /// From now on, HTTPS at `address` answers with a certificate a trusted authority signed for `names`.
    pub fn serve(&self, address: IpAddr, names: &[&str]) {
        let names = names.iter().map(|n| n.to_ascii_lowercase()).collect();
        lock(&self.served).insert(address, Served::Trusted(names));
    }

    /// From now on, HTTPS at `address` answers with a certificate no trusted authority signed.
    pub fn serve_untrusted(&self, address: IpAddr) {
        lock(&self.served).insert(address, Served::Untrusted);
    }

    /// Nothing answers HTTPS at `address` from now on.
    pub fn stop(&self, address: IpAddr) {
        lock(&self.served).remove(&address);
    }

    /// Every domain and address asked, in order.
    pub fn asked(&self) -> Vec<(String, IpAddr)> {
        lock(&self.asked).clone()
    }
}

fn covers(name: &str, domain: &str) -> bool {
    match name.strip_prefix("*.") {
        Some(parent) => domain.split_once('.').is_some_and(|(_, rest)| rest == parent),
        None => name == domain,
    }
}

impl CertificateProbe for MemoryCertificates {
    async fn check(&self, domain: &str, address: IpAddr) -> Result<(), String> {
        lock(&self.asked).push((domain.to_owned(), address));
        let domain = domain.to_ascii_lowercase();
        match lock(&self.served).get(&address) {
            None => Err(format!("nothing answered HTTPS at {address}")),
            Some(Served::Untrusted) => Err("no authority browsers trust signed its certificate".to_owned()),
            Some(Served::Trusted(names)) if names.iter().any(|n| covers(n, &domain)) => Ok(()),
            Some(Served::Trusted(names)) => {
                Err(format!("its certificate is for {}, not {domain}", names.join(", ")))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::domain_check::{
        CANNED_NAMES, CANNED_TLS_NAME, CANNED_TXT, CannedAnswer, CannedServers, canned_resolved,
    };

    use super::*;

    fn canned_dns() -> MemoryResolver {
        let resolver = MemoryResolver::default();
        for canned in &CANNED_NAMES {
            match canned.answer {
                CannedAnswer::Records => resolver.answer(canned.name, canned_resolved(canned)),
                CannedAnswer::NoSuchName => {}
                CannedAnswer::Failure => resolver.fail(canned.name, "DNS answered SERVFAIL"),
            }
        }
        for (name, values) in &CANNED_TXT {
            resolver.answer_txt(name, values);
        }
        resolver
    }

    fn canned_https() -> (MemoryCertificates, CannedServers) {
        let servers = CannedServers {
            valid: "203.0.113.10".parse().unwrap(),
            untrusted: "203.0.113.11".parse().unwrap(),
            nothing: "203.0.113.12".parse().unwrap(),
        };
        let probe = MemoryCertificates::default();
        probe.serve(servers.valid, &[CANNED_TLS_NAME]);
        probe.serve_untrusted(servers.untrusted);
        (probe, servers)
    }

    weft_testkit::domain_resolver_contract!((canned_dns(), ()));
    weft_testkit::certificate_probe_contract!((canned_https(), ()));

    #[test]
    fn a_wildcard_certificate_covers_one_label_under_its_name() {
        assert!(covers("*.shop.example", "www.shop.example"));
        assert!(!covers("*.shop.example", "a.b.shop.example"));
        assert!(!covers("*.shop.example", "shop.example"));
    }
}
