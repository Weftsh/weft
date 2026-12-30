//! `Dns` over Amazon Route 53 (decision 0050), for an operator whose domains are Route 53 hosted zones. Route 53
//! has no comments on records, so Weft marks each name it keeps the way external-dns does: a TXT record beside
//! the name's A and AAAA records, holding `MARK`. Weft reads, changes and removes only names with that mark,
//! each name's records in one change batch, which Route 53 applies whole or not at all; a name where the
//! owner has records of the same kinds is refused, never taken over. The IAM key needs
//! `route53:ListHostedZonesByName`, `route53:ListResourceRecordSets` and `route53:ChangeResourceRecordSets`.
//! The values of DNS-01 challenges are a TXT set of their own at each challenge name (`challenges.rs`).

mod api;
mod challenges;
mod sigv4;
mod xml;

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use weft_domain::RECORD_TTL_SECONDS;
use weft_ports::{Allowance, Dns, DnsError, DnsListing, MOST_PAGES};
use weft_reach::Trust;

use api::{Api, NEEDS, blocking};
use xml::{Element, escape};

pub use challenges::CHALLENGE_MARK;
pub use sigv4::Credentials;

/// Route 53's own API.
pub const API: &str = "https://route53.amazonaws.com";

/// The TXT value beside every name Weft keeps, quoted as TXT values are.
pub const MARK: &str = "\"Kept by Weft: points an app's name at the servers that run it\"";

/// The kinds of record Weft keeps at a name; one of the owner's of these kinds at a name keeps Weft off it.
const KINDS: [&str; 4] = ["A", "AAAA", "TXT", "CNAME"];

/// Publishes names under Weft's domains in the Route 53 hosted zones that hold them.
#[derive(Debug, Clone)]
pub struct Route53 {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    api: Api,
    /// Weft's domains, lowercase, longest first, so a name falls in the most specific one.
    domains: Vec<String>,
    /// Each domain's hosted zone id, once found.
    zones: Mutex<BTreeMap<String, String>>,
}

/// One record set: its TTL as Route 53 gave it (a deletion must name it exactly), and its values.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordSet {
    ttl: String,
    values: Vec<String>,
}

/// A name's record sets, by kind.
type Sets = BTreeMap<String, RecordSet>;

impl Route53 {
    /// Publishes names under `domains` with `credentials`, at Route 53's own API.
    pub fn new(credentials: Credentials, domains: &[&str], trust: &Trust) -> Self {
        Self::at(API, credentials, domains, trust)
    }

    /// The same, at the API at `base` (a scheme and an authority: a proxy, or a stand-in).
    pub fn at(base: &str, credentials: Credentials, domains: &[&str], trust: &Trust) -> Self {
        let mut domains: Vec<String> = domains.iter().map(|d| lowercase(d)).collect();
        domains.sort_by_key(|d| std::cmp::Reverse(d.len()));
        domains.dedup();
        let inner = Inner { api: Api::at(base, credentials, trust), domains, zones: Mutex::default() };
        Self { inner: Arc::new(inner) }
    }
}

impl Dns for Route53 {
    /// For a whole AWS account, whose other tools' calls count too.
    const ALLOWANCE: Option<Allowance> = Some(Allowance { calls: 5, within: Duration::from_secs(1) });

    async fn listed(&self) -> Result<DnsListing, DnsError> {
        let inner = Arc::clone(&self.inner);
        blocking(move || inner.forgetting_zones_on_error(|inner| inner.listed())).await
    }

    async fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        let (inner, name, addresses) = (Arc::clone(&self.inner), lowercase(name), addresses.clone());
        blocking(move || inner.forgetting_zones_on_error(|inner| inner.publish(&name, &addresses))).await
    }

    async fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        let (inner, name, value) = (Arc::clone(&self.inner), name.to_owned(), value.to_owned());
        blocking(move || inner.forgetting_zones_on_error(|inner| inner.add_challenge(&name, &value))).await
    }

    async fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        let (inner, name, value) = (Arc::clone(&self.inner), name.to_owned(), value.to_owned());
        blocking(move || inner.forgetting_zones_on_error(|inner| inner.remove_challenge(&name, &value))).await
    }
}

impl Inner {
    /// Runs `work`, and looks zones up afresh next time if it failed: a zone may have been moved or removed.
    fn forgetting_zones_on_error<T>(
        &self,
        work: impl FnOnce(&Self) -> Result<T, DnsError>,
    ) -> Result<T, DnsError> {
        let done = work(self);
        if done.is_err() {
            self.zones.lock().unwrap_or_else(PoisonError::into_inner).clear();
        }
        done
    }

    fn listed(&self) -> Result<DnsListing, DnsError> {
        let (mut found, before) = (DnsListing::default(), self.api.calls());
        let mut listed = BTreeSet::new();
        for domain in &self.domains {
            let id = self.zone(domain)?;
            if !listed.insert(id.clone()) {
                continue; // Another of Weft's domains is in the same zone, and its records are listed already.
            }
            for (name, sets) in self.every_name(&id)?.into_iter().filter(|(n, _)| self.domain_of(n).is_some())
            {
                if let Some(values) = challenges::at(&name, &sets) {
                    found.challenges.insert(name.clone(), values);
                }
                let addresses = addresses(&sets);
                if is_ours(&sets) && !addresses.is_empty() {
                    found.names.insert(name, addresses);
                }
            }
        }
        found.calls = self.api.calls().wrapping_sub(before);
        Ok(found)
    }

    /// Brings the name's A and AAAA records to `addresses`, and its mark with them, in one change batch.
    fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        let domain = self.domain_of(name).ok_or_else(|| {
            DnsError::Refused(format!(
                "{name} is not a name under Weft's domains ({})",
                self.domains.join(", ")
            ))
        })?;
        let zone = self.zone(domain)?;
        let sets = self.sets_at(&zone, name)?;
        let ours = is_ours(&sets);
        if !ours {
            let theirs: Vec<&str> = KINDS.into_iter().filter(|kind| sets.contains_key(*kind)).collect();
            match (addresses.is_empty(), theirs.is_empty()) {
                (true, _) => return Ok(()), // Nothing of Weft's is there to remove.
                (false, false) => {
                    return Err(DnsError::Refused(format!(
                        "{name} has records of its owner's in Route 53 ({}): Weft leaves them as they are",
                        theirs.join(", ")
                    )));
                }
                (false, true) => {}
            }
        }
        let ttl = RECORD_TTL_SECONDS.to_string();
        let mut changes: Vec<(&str, &str, RecordSet)> = Vec::new();
        for (kind, v4) in [("A", true), ("AAAA", false)] {
            let wanted: Vec<String> =
                addresses.iter().filter(|a| a.is_ipv4() == v4).map(ToString::to_string).collect();
            let wanted = RecordSet { ttl: ttl.clone(), values: wanted };
            match sets.get(kind) {
                Some(current) if wanted.values.is_empty() => changes.push(("DELETE", kind, current.clone())),
                Some(current) if same(current, &wanted) => {}
                _ if wanted.values.is_empty() => {}
                _ => changes.push(("UPSERT", kind, wanted)),
            }
        }
        match (addresses.is_empty(), sets.get("TXT")) {
            (true, Some(mark)) => changes.push(("DELETE", "TXT", mark.clone())),
            (false, _) if !ours => {
                changes.push(("UPSERT", "TXT", RecordSet { ttl, values: vec![MARK.to_owned()] }));
            }
            _ => {}
        }
        if changes.is_empty() {
            return Ok(());
        }
        self.api.post(&format!("/2013-04-01/hostedzone/{zone}/rrset/"), &batch(name, &changes))?;
        Ok(())
    }

    /// The domain of Weft's that `name` is under: a name inside it, never the domain itself.
    fn domain_of(&self, name: &str) -> Option<&str> {
        self.domains
            .iter()
            .find(|domain| {
                name.strip_suffix(domain.as_str()).is_some_and(|rest| rest.len() > 1 && rest.ends_with('.'))
            })
            .map(String::as_str)
    }

    /// The id of the public hosted zone that holds `domain`: the domain's own, or its nearest parent's.
    fn zone(&self, domain: &str) -> Result<String, DnsError> {
        if let Some(id) = self.zones.lock().unwrap_or_else(PoisonError::into_inner).get(domain) {
            return Ok(id.clone());
        }
        let parents = domain.match_indices('.').filter_map(|(at, _)| domain.get(at + 1..));
        for candidate in std::iter::once(domain).chain(parents).filter(|c| c.contains('.')) {
            let answer = self
                .api
                .get("/2013-04-01/hostedzonesbyname", &[("dnsname", candidate), ("maxitems", "10")])?;
            let found =
                answer.child("HostedZones").into_iter().flat_map(|zones| zones.all("HostedZone")).find(
                    |zone| {
                        let private =
                            zone.at(&["Config", "PrivateZone"]).is_some_and(|p| p.text.trim() == "true");
                        zone.text_of("Name").is_some_and(|name| lowercase(name) == candidate) && !private
                    },
                );
            if let Some(id) = found.and_then(|zone| zone.text_of("Id")) {
                let id = id.trim_start_matches("/hostedzone/").to_owned();
                self.zones
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(domain.to_owned(), id.clone());
                return Ok(id);
            }
        }
        Err(DnsError::Refused(format!(
            "Route 53 has no public hosted zone holding {domain} that this key can see: make one, or give the key {NEEDS} on it"
        )))
    }

    /// The record sets at `name`: Route 53 lists from the name given, so they come first.
    fn sets_at(&self, zone: &str, name: &str) -> Result<Sets, DnsError> {
        let fqdn = format!("{name}.");
        let answer = self
            .api
            .get(&format!("/2013-04-01/hostedzone/{zone}/rrset"), &[("name", &fqdn), ("maxitems", "100")])?;
        let mut sets = Sets::new();
        for (at, kind, set) in record_sets(&answer) {
            if at != name {
                break;
            }
            sets.insert(kind, set);
        }
        Ok(sets)
    }

    /// Every name in the zone with its record sets, reading every page.
    fn every_name(&self, zone: &str) -> Result<BTreeMap<String, Sets>, DnsError> {
        let path = format!("/2013-04-01/hostedzone/{zone}/rrset");
        let mut names: BTreeMap<String, Sets> = BTreeMap::new();
        let mut next: Option<(String, String)> = None;
        for _ in 0..MOST_PAGES {
            let mut query = vec![("maxitems", "300")];
            if let Some((name, kind)) = &next {
                query.extend([("name", name.as_str()), ("type", kind.as_str())]);
            }
            let answer = self.api.get(&path, &query)?;
            for (name, kind, set) in record_sets(&answer) {
                names.entry(name).or_default().insert(kind, set);
            }
            let more = answer.text_of("IsTruncated") == Some("true");
            match (more, answer.text_of("NextRecordName"), answer.text_of("NextRecordType")) {
                (true, Some(name), Some(kind)) => next = Some((name.to_owned(), kind.to_owned())),
                _ => return Ok(names),
            }
        }
        Err(DnsError::Unavailable(format!(
            "Route 53 listed more than {MOST_PAGES} pages of {zone}'s records"
        )))
    }
}

/// The record sets in a listing, in its order: (name, kind, set).
fn record_sets(answer: &Element) -> Vec<(String, String, RecordSet)> {
    let sets = answer.child("ResourceRecordSets").into_iter().flat_map(|sets| sets.all("ResourceRecordSet"));
    sets.filter_map(|set| {
        let (name, kind) = (lowercase(set.text_of("Name")?), set.text_of("Type")?.to_owned());
        let records = set.child("ResourceRecords").into_iter().flat_map(|r| r.all("ResourceRecord"));
        let values = records.filter_map(|r| r.text_of("Value")).map(str::to_owned).collect();
        Some((name, kind, RecordSet { ttl: set.text_of("TTL").unwrap_or("300").to_owned(), values }))
    })
    .collect()
}

fn is_ours(sets: &Sets) -> bool {
    sets.get("TXT").is_some_and(|mark| mark.values == [MARK])
}

fn addresses(sets: &Sets) -> BTreeSet<IpAddr> {
    ["A", "AAAA"]
        .iter()
        .filter_map(|kind| sets.get(*kind))
        .flat_map(|set| &set.values)
        .filter_map(|v| v.parse().ok())
        .collect()
}

/// Whether two record sets hold the same values (in any order) with the same TTL.
fn same(a: &RecordSet, b: &RecordSet) -> bool {
    let values = |set: &RecordSet| set.values.iter().cloned().collect::<BTreeSet<_>>();
    a.ttl == b.ttl && values(a) == values(b)
}

/// A change batch for `name`'s record sets.
fn batch(name: &str, changes: &[(&str, &str, RecordSet)]) -> String {
    let changes: String = changes
        .iter()
        .map(|(action, kind, set)| {
            let values: String = set
                .values
                .iter()
                .map(|v| format!("<ResourceRecord><Value>{}</Value></ResourceRecord>", escape(v)))
                .collect();
            format!(
                "<Change><Action>{action}</Action><ResourceRecordSet><Name>{name}.</Name><Type>{kind}</Type>\
                 <TTL>{}</TTL><ResourceRecords>{values}</ResourceRecords></ResourceRecordSet></Change>",
                escape(&set.ttl)
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ChangeResourceRecordSetsRequest \
         xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\"><ChangeBatch><Comment>Weft: {name}</Comment>\
         <Changes>{changes}</Changes></ChangeBatch></ChangeResourceRecordSetsRequest>"
    )
}

/// A DNS name as Weft keeps it: no space around it, no final dot, lowercase.
fn lowercase(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod closing_tests;
#[cfg(test)]
#[path = "stand_in.rs"]
mod stand_in;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;
#[cfg(test)]
#[path = "trust_tests.rs"]
mod trust_tests;
#[cfg(test)]
#[cfg(feature = "route53")]
#[path = "zone_tests.rs"]
mod zone_tests;
