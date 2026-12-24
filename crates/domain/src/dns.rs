//! What Weft publishes in DNS for its own domains (decision 0050): each app's name on the platform and
//! previews domains, pointing at the servers that route it. The zone is derived from where apps run, never
//! edited by hand, and a publisher is brought to it by changes worked out here.

use std::collections::{BTreeMap, BTreeSet};

// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::IpAddr;

use crate::address::is_public;
use crate::hostname::OurDomains;

/// Names and the addresses each points at: an A record for each IPv4 address, an AAAA for each IPv6 one.
pub type Zone = BTreeMap<String, BTreeSet<IpAddr>>;

/// How long a resolver may keep an answer: short, so a name follows its app to another server within a minute.
pub const RECORD_TTL_SECONDS: u32 = 60;

/// One step towards the wanted zone: `name` pointed at exactly `addresses`, or removed when there are none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZoneChange {
    pub name: String,
    pub addresses: BTreeSet<IpAddr>,
}

impl ZoneChange {
    pub fn removes(&self) -> bool {
        self.addresses.is_empty()
    }
}

/// `name` as a zone holds it: in lower case, with no dot at its end.
pub fn zone_name(name: &str) -> String {
    name.trim_end_matches('.').to_ascii_lowercase()
}

/// The zone to publish from each name and the addresses of the servers that route it: names outside `ours`
/// left out, and every address not on the public internet unless `private` allows it, so that our domains
/// never point into someone's own network. A name given twice points at both lists; a name left with no
/// address is not published.
pub fn wanted_zone(
    names: impl IntoIterator<Item = (String, BTreeSet<IpAddr>)>,
    ours: OurDomains<'_>,
    private: bool,
) -> Zone {
    let mut zone = Zone::new();
    for (name, addresses) in names {
        if !ours.holds(&name) {
            continue;
        }
        let kept = addresses.into_iter().filter(|address| private || is_public(*address));
        zone.entry(zone_name(&name)).or_default().extend(kept);
    }
    zone.retain(|_, addresses| !addresses.is_empty());
    zone
}

/// What brings `published` to `wanted`, by name: each name missing or pointing elsewhere set to its wanted
/// addresses, each of our names no longer wanted removed. A published name outside `ours` is left as it is.
pub fn zone_changes(published: &Zone, wanted: &Zone, ours: OurDomains<'_>) -> Vec<ZoneChange> {
    let names: BTreeSet<&String> = published.keys().chain(wanted.keys()).collect();
    names
        .into_iter()
        .filter(|name| ours.holds(name))
        .filter_map(|name| {
            let want = wanted.get(name).cloned().unwrap_or_default();
            // Published at no address: what a change cut off left, to finish or to remove.
            let half_made = published.get(name).is_some_and(BTreeSet::is_empty);
            let have = published.get(name).cloned().unwrap_or_default();
            (half_made || want != have).then(|| ZoneChange { name: name.clone(), addresses: want })
        })
        .collect()
}

#[cfg(test)]
#[path = "dns_tests.rs"]
mod tests;
