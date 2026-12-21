//! The one DNS record a custom domain needs to reach production (decision 0064): a CNAME to production's own name
//! where DNS allows one and Weft publishes that name, so the domain follows production to whichever server runs it;
//! otherwise an A or AAAA record to each address production is reached at.

use std::collections::BTreeSet;

// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::IpAddr;

use crate::custom_domain::CustomDomain;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordType {
    Cname,
    A,
    Aaaa,
}

impl RecordType {
    /// As DNS providers write it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Cname => "CNAME",
            Self::A => "A",
            Self::Aaaa => "AAAA",
        }
    }
}

/// A record to make at the DNS provider that keeps the domain's zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsRecord {
    pub kind: RecordType,
    /// Its name in its zone, as providers ask for it: `www` for www.shop.example, `@` for shop.example itself.
    pub name: String,
    /// The zone it goes in: the domain's registrable domain.
    pub zone: String,
    /// What it points at: production's own name, or an address.
    pub value: String,
}

/// Where production is reached, as a custom domain's DNS sees it.
#[derive(Debug, Clone, Copy)]
pub struct Production<'a> {
    /// Production's own name on the platform domain.
    pub host: &'a str,
    /// Whether Weft publishes its names in DNS, so that `host` resolves to wherever production runs.
    pub published: bool,
    /// The addresses of the servers production is reached at; none while it runs nowhere.
    pub addresses: &'a BTreeSet<IpAddr>,
}

/// The record `domain` needs to reach `production`: one CNAME, an A or AAAA record per address, or none while
/// there is nothing to point it at.
pub fn records_for(domain: &CustomDomain, production: Production<'_>) -> Vec<DnsRecord> {
    let zone = domain.zone();
    let name = name_in_zone(domain);
    let record =
        |kind, value: String| DnsRecord { kind, name: name.to_owned(), zone: zone.to_owned(), value };
    if !points_by_address(domain, production.published) {
        return vec![record(RecordType::Cname, production.host.to_owned())];
    }
    let kind = |address: &IpAddr| if address.is_ipv4() { RecordType::A } else { RecordType::Aaaa };
    production.addresses.iter().map(|address| record(kind(address), address.to_string())).collect()
}

/// Whether `domain` reaches production by its servers' addresses, so its record has to be changed by hand at its own
/// DNS provider whenever production moves to another server: always, unless Weft publishes production's name and
/// the domain may be a CNAME to it, which DNS allows anywhere but at a zone's apex, beside the zone's own SOA and NS
/// records.
pub fn points_by_address(domain: &CustomDomain, published: bool) -> bool {
    !published || name_in_zone(domain) == "@"
}

/// Its name in its zone, as DNS providers ask for it: `www` for www.shop.example, `@` for the zone itself.
#[must_use]
pub fn name_in_zone(domain: &CustomDomain) -> &str {
    domain.as_str().strip_suffix(domain.zone()).and_then(|rest| rest.strip_suffix('.')).unwrap_or("@")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn domain(text: &str) -> CustomDomain {
        CustomDomain::parse(text, &[]).unwrap()
    }

    fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
        addresses.iter().map(|a| a.parse().unwrap()).collect()
    }

    fn shown(records: &[DnsRecord]) -> Vec<String> {
        records.iter().map(|r| format!("{} {} {} in {}", r.kind.as_str(), r.name, r.value, r.zone)).collect()
    }

    #[test]
    fn points_a_domain_under_its_zone_at_productions_own_name_when_weft_publishes_it() {
        let addresses = at(&["95.217.0.10"]);
        let production = Production { host: "shop.weft.sh", published: true, addresses: &addresses };
        assert_eq!(
            shown(&records_for(&domain("www.shop.example"), production)),
            ["CNAME www shop.weft.sh in shop.example"]
        );
        assert_eq!(
            shown(&records_for(&domain("a.b.shop.co.uk"), production)),
            ["CNAME a.b shop.weft.sh in shop.co.uk"]
        );
    }

    #[test]
    fn says_the_cname_before_production_runs_anywhere_since_it_resolves_once_it_does() {
        let none = BTreeSet::new();
        let production = Production { host: "shop.weft.sh", published: true, addresses: &none };
        assert_eq!(
            shown(&records_for(&domain("www.shop.example"), production)),
            ["CNAME www shop.weft.sh in shop.example"]
        );
    }

    #[test]
    fn points_a_zones_apex_at_productions_addresses_since_dns_allows_no_cname_there() {
        let addresses = at(&["95.217.0.10", "2a01:4f9::1"]);
        let production = Production { host: "shop.weft.sh", published: true, addresses: &addresses };
        assert_eq!(
            shown(&records_for(&domain("shop.co.uk"), production)),
            ["A @ 95.217.0.10 in shop.co.uk", "AAAA @ 2a01:4f9::1 in shop.co.uk"]
        );
    }

    #[test]
    fn points_every_domain_at_an_address_when_weft_publishes_no_names() {
        let addresses = at(&["10.0.0.5"]);
        let production = Production { host: "shop.weft.sh", published: false, addresses: &addresses };
        assert_eq!(
            shown(&records_for(&domain("www.shop.example"), production)),
            ["A www 10.0.0.5 in shop.example"]
        );
    }

    #[test]
    fn says_which_domains_follow_production_on_their_own_and_which_by_hand() {
        assert!(!points_by_address(&domain("www.shop.example"), true));
        assert!(points_by_address(&domain("shop.example"), true));
        assert!(points_by_address(&domain("www.shop.example"), false));
    }

    #[test]
    fn has_nothing_to_point_at_while_production_needs_an_address_and_runs_nowhere() {
        let none = BTreeSet::new();
        let production = Production { host: "shop.weft.sh", published: true, addresses: &none };
        assert!(records_for(&domain("shop.example"), production).is_empty());
        let unpublished = Production { published: false, ..production };
        assert!(records_for(&domain("www.shop.example"), unpublished).is_empty());
    }
}
