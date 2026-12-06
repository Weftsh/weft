//! The `DomainResolver` and `CertificateProbe` contracts (decision 0098).
//!
//! - `weft_testkit::domain_resolver_contract!(async make(), run)`: `make` gives `(resolver, guard)`, a resolver whose
//!   DNS answers as `CANNED_NAMES` say.
//! - `weft_testkit::certificate_probe_contract!(async make(), run)`: `make` gives `((probe, servers), guard)`, where
//!   HTTPS at `servers.valid` answers for `CANNED_TLS_NAME` with a certificate the probe trusts, at
//!   `servers.untrusted` with one for the same name that no authority it trusts signed, and nothing answers at
//!   `servers.nothing`.

// `core::net` holds addresses alone, no sockets.
use core::net::IpAddr;

use weft_domain::Resolved;
use weft_ports::{CertificateProbe, DomainResolver};

/// How DNS answers for a canned name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannedAnswer {
    /// Its records: each alias as a CNAME to the next, then the last name's addresses.
    Records,
    /// No such name (NXDOMAIN).
    NoSuchName,
    /// DNS fails for it (SERVFAIL).
    Failure,
}

/// A name and what DNS holds for it.
#[derive(Debug, Clone, Copy)]
pub struct CannedName {
    pub name: &'static str,
    pub answer: CannedAnswer,
    /// The names it is an alias of, in order: `name` is a CNAME to the first, and each to the next.
    pub aliases: &'static [&'static str],
    /// The last name's IPv4 addresses.
    pub v4: &'static [&'static str],
    /// The last name's IPv6 addresses.
    pub v6: &'static [&'static str],
}

const fn records(
    name: &'static str,
    aliases: &'static [&'static str],
    v4: &'static [&'static str],
) -> CannedName {
    CannedName { name, answer: CannedAnswer::Records, aliases, v4, v6: &[] }
}

const fn answered(name: &'static str, answer: CannedAnswer) -> CannedName {
    CannedName { name, answer, aliases: &[], v4: &[], v6: &[] }
}

/// What DNS holds for the contract's names.
pub const CANNED_NAMES: [CannedName; 6] = [
    records("www.shop.example", &["shop.weft.test"], &["95.217.0.10"]),
    records("www.moved.example", &["www.moved.example.cdn.example", "edge.cdn.example"], &["198.51.100.7"]),
    CannedName {
        name: "shop.example",
        answer: CannedAnswer::Records,
        aliases: &[],
        v4: &["95.217.0.10"],
        v6: &["2a01:4f9::10"],
    },
    records("bare.example", &[], &[]),
    answered("nowhere.example", CannedAnswer::NoSuchName),
    answered("broken.example", CannedAnswer::Failure),
];

/// The canned entry for `name`, ignoring case and a trailing dot.
pub fn canned_name(name: &str) -> Option<&'static CannedName> {
    let name = name.trim_end_matches('.');
    CANNED_NAMES.iter().find(|canned| canned.name.eq_ignore_ascii_case(name))
}

/// What a resolver should make of a canned name that answers.
pub fn canned_resolved(canned: &CannedName) -> Resolved {
    let address = |a: &&str| a.parse::<IpAddr>().unwrap();
    Resolved {
        aliases: canned.aliases.iter().map(|a| (*a).to_owned()).collect(),
        addresses: canned.v4.iter().chain(canned.v6).map(address).collect(),
    }
}

fn lowered(resolved: Resolved) -> Resolved {
    let aliases = resolved.aliases.iter().map(|a| a.trim_end_matches('.').to_ascii_lowercase()).collect();
    Resolved { aliases, addresses: resolved.addresses }
}

fn expected(name: &str) -> Resolved {
    canned_resolved(canned_name(name).unwrap())
}

pub async fn follows_a_cname_to_its_addresses(resolver: &impl DomainResolver) {
    let found = resolver.resolve("www.shop.example").await.map(lowered);
    assert_eq!(found, Ok(expected("www.shop.example")));
}

pub async fn keeps_every_name_in_a_chain_of_aliases_in_order(resolver: &impl DomainResolver) {
    let found = resolver.resolve("WWW.Moved.Example.").await.map(lowered);
    assert_eq!(found, Ok(expected("www.moved.example")));
}

pub async fn finds_the_addresses_of_both_families(resolver: &impl DomainResolver) {
    let found = resolver.resolve("shop.example").await.map(lowered);
    assert_eq!(found, Ok(expected("shop.example")));
}

pub async fn finds_nothing_for_a_name_dns_holds_no_record_for(resolver: &impl DomainResolver) {
    assert_eq!(resolver.resolve("nowhere.example").await, Ok(Resolved::default()), "no such name");
    assert_eq!(resolver.resolve("bare.example").await, Ok(Resolved::default()), "a name with no address");
}

pub async fn says_why_when_dns_gives_no_answer_either_way(resolver: &impl DomainResolver) {
    let found = resolver.resolve("broken.example").await;
    assert!(matches!(&found, Err(why) if !why.is_empty()), "{found:?}");
}

#[macro_export]
macro_rules! domain_resolver_contract {
    (async $make:expr, $run:path) => {
        mod domain_resolver_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_check; async $make, $run; follows_a_cname_to_its_addresses,
                keeps_every_name_in_a_chain_of_aliases_in_order, finds_the_addresses_of_both_families,
                finds_nothing_for_a_name_dns_holds_no_record_for, says_why_when_dns_gives_no_answer_either_way);
        }
    };
    ($make:expr) => {
        mod domain_resolver_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_check; sync $make; follows_a_cname_to_its_addresses,
                keeps_every_name_in_a_chain_of_aliases_in_order, finds_the_addresses_of_both_families,
                finds_nothing_for_a_name_dns_holds_no_record_for, says_why_when_dns_gives_no_answer_either_way);
        }
    };
}

/// The name the contract's HTTPS servers answer for.
pub const CANNED_TLS_NAME: &str = "www.canned-shop.com";

/// Where the contract's HTTPS servers are.
#[derive(Debug, Clone, Copy)]
pub struct CannedServers {
    /// Answers for `CANNED_TLS_NAME` with a certificate the probe trusts.
    pub valid: IpAddr,
    /// Answers for `CANNED_TLS_NAME` with a certificate no authority the probe trusts signed.
    pub untrusted: IpAddr,
    /// Nothing answers here.
    pub nothing: IpAddr,
}

pub async fn finds_a_certificate_valid_for_its_name(subject: &(impl CertificateProbe, CannedServers)) {
    let (probe, servers) = subject;
    assert_eq!(probe.check(CANNED_TLS_NAME, servers.valid).await, Ok(()));
}

pub async fn refuses_a_certificate_for_another_name(subject: &(impl CertificateProbe, CannedServers)) {
    let (probe, servers) = subject;
    let found = probe.check("shop.another-name.com", servers.valid).await;
    assert!(matches!(&found, Err(why) if !why.is_empty()), "{found:?}");
}

pub async fn refuses_a_certificate_no_trusted_authority_signed(
    subject: &(impl CertificateProbe, CannedServers),
) {
    let (probe, servers) = subject;
    let found = probe.check(CANNED_TLS_NAME, servers.untrusted).await;
    assert!(matches!(&found, Err(why) if !why.is_empty()), "{found:?}");
}

pub async fn finds_no_answer_where_nothing_listens_for_https(
    subject: &(impl CertificateProbe, CannedServers),
) {
    let (probe, servers) = subject;
    let found = probe.check(CANNED_TLS_NAME, servers.nothing).await;
    assert!(matches!(&found, Err(why) if !why.is_empty()), "{found:?}");
}

#[macro_export]
macro_rules! certificate_probe_contract {
    (async $make:expr, $run:path) => {
        mod certificate_probe_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_check; async $make, $run; finds_a_certificate_valid_for_its_name,
                refuses_a_certificate_for_another_name, refuses_a_certificate_no_trusted_authority_signed,
                finds_no_answer_where_nothing_listens_for_https);
        }
    };
    ($make:expr) => {
        mod certificate_probe_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_check; sync $make; finds_a_certificate_valid_for_its_name,
                refuses_a_certificate_for_another_name, refuses_a_certificate_no_trusted_authority_signed,
                finds_no_answer_where_nothing_listens_for_https);
        }
    };
}
