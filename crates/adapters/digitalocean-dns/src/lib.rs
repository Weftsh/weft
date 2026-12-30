//! `Dns` over DigitalOcean's Domains API (decision 0195), for an operator whose domains are DigitalOcean
//! domains. DigitalOcean has no comments on records, so Weft marks each name it keeps the way Route 53 does:
//! a TXT record beside the name's A and AAAA records, holding `MARK`. Weft reads, changes and removes only
//! names with that mark; a name where the owner has records of the same kinds is refused, never taken over.
//! Each record is a call of its own, so the mark is the first made and the last removed: cut off anywhere, what is
//! left at a name is still known for Weft's, and the next pass finishes it.
//! The token needs `SCOPES` on each domain. The values of DNS-01 challenges are TXT records of their own beside
//! `CHALLENGE_MARK` (`challenges.rs`).

mod api;
mod challenges;

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use weft_domain::RECORD_TTL_SECONDS;
use weft_ports::{Allowance, Dns, DnsError, DnsListing, MOST_PAGES};
use weft_reach::Trust;

use api::{Api, Call, NO_SUCH_RECORD, blocking};

pub use challenges::CHALLENGE_MARK;

/// DigitalOcean's Domains API (paths under `/v2`).
pub const API: &str = "https://api.digitalocean.com/v2";

/// The TXT value beside every name Weft keeps.
pub const MARK: &str = "Kept by Weft: points an app's name at the servers that run it";

/// What the token must be allowed on the domains that hold Weft's names (each call's `security`, in DigitalOcean's
/// OpenAPI document): with no `domain:delete`, no name would ever be moved or taken down.
pub(crate) const SCOPES: &str = "domain:read, domain:create and domain:delete";

/// The kinds of record Weft keeps at a name; one of the owner's of these kinds at a name keeps Weft off it.
pub(crate) const KINDS: [&str; 4] = ["A", "AAAA", "TXT", "CNAME"];

/// How many records a page of a list holds.
const PAGE: &str = "200";

/// Publishes names under Weft's domains in the DigitalOcean domains that hold them.
#[derive(Debug, Clone)]
pub struct DigitalOcean {
    inner: Arc<Inner>,
}

#[derive(Debug)]
pub(crate) struct Inner {
    api: Api,
    /// Weft's domains, lowercase, longest first, so a name falls in the most specific one.
    domains: Vec<String>,
    /// Each of Weft's domains' DigitalOcean domain name, once found.
    zones: Mutex<BTreeMap<String, String>>,
}

/// One record DigitalOcean holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    id: u64,
    kind: String,
    name: String,
    data: String,
}

impl DigitalOcean {
    /// Publishes names under `domains` with `token`, at DigitalOcean's own API.
    pub fn new(token: &str, domains: &[&str], trust: &Trust) -> Self {
        Self::at(API, token, domains, trust)
    }

    /// The same, at the API at `base` (a proxy, or a stand-in).
    pub fn at(base: &str, token: &str, domains: &[&str], trust: &Trust) -> Self {
        let mut domains: Vec<String> = domains.iter().map(|d| lowercase(d)).collect();
        domains.sort_by_key(|d| std::cmp::Reverse(d.len()));
        domains.dedup();
        let inner = Inner { api: Api::at(base, token, trust), domains, zones: Mutex::default() };
        Self { inner: Arc::new(inner) }
    }
}

impl Dns for DigitalOcean {
    /// For one token; and 250 a minute, over which it says how long to wait.
    const ALLOWANCE: Option<Allowance> = Some(Allowance { calls: 5_000, within: Duration::from_secs(3_600) });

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
    /// Runs `work`, and looks zones up afresh next time if it failed: a domain may have been moved or removed.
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
                continue;
            }
            for (name, records) in
                self.every_name(&id)?.into_iter().filter(|(n, _)| self.domain_of(n).is_some())
            {
                if let Some(values) = challenges::at(&name, &records) {
                    found.challenges.insert(name.clone(), values);
                }
                // A mark alone is a name half made or half removed: listed with no address, so that it is finished.
                if is_ours(&records) {
                    found.names.insert(name, addresses(&records));
                }
            }
        }
        found.calls = self.api.calls().wrapping_sub(before);
        Ok(found)
    }

    /// Brings the name's A and AAAA records to `addresses`, and its mark with them.
    fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        let domain = self.domain_of(name).ok_or_else(|| {
            DnsError::Refused(format!(
                "{name} is not a name under Weft's domains ({})",
                self.domains.join(", ")
            ))
        })?;
        let zone = self.zone(domain)?;
        let at = self.records_at(&zone, name)?;
        let ours = is_ours(&at);
        if !ours {
            let theirs: Vec<&str> =
                KINDS.into_iter().filter(|kind| at.iter().any(|r| r.kind == *kind)).collect();
            match (addresses.is_empty(), theirs.is_empty()) {
                (true, _) => return Ok(()),
                (false, false) => {
                    return Err(DnsError::Refused(format!(
                        "{name} has records of its owner's in DigitalOcean ({}): Weft leaves them as they are",
                        theirs.join(", ")
                    )));
                }
                (false, true) => {}
            }
        }
        if addresses.is_empty() {
            // The mark last: an address left without it would pass for the owner's, and never be removed.
            let addresses = at.iter().filter(|r| matches!(r.kind.as_str(), "A" | "AAAA"));
            for record in addresses.chain(at.iter().filter(|r| r.is_mark())) {
                self.remove_record(&zone, record.id)?;
            }
            return Ok(());
        }
        if !ours {
            // And first, for the same reason.
            self.create_record(&zone, name, "TXT", MARK)?;
        }
        let mut kept = BTreeSet::new();
        let mut extra = Vec::new();
        for record in &at {
            if record.is_mark() {
                continue;
            }
            let Ok(address) = record.data.parse::<IpAddr>() else {
                continue;
            };
            let kind_matches =
                matches!((record.kind.as_str(), address), ("A", IpAddr::V4(_)) | ("AAAA", IpAddr::V6(_)));
            if !kind_matches {
                continue;
            }
            match addresses.contains(&address) && kept.insert(address) {
                true => {}
                false => extra.push(record.id),
            }
        }
        for address in addresses.difference(&kept) {
            let kind = if address.is_ipv4() { "A" } else { "AAAA" };
            self.create_record(&zone, name, kind, &address.to_string())?;
        }
        for id in extra {
            self.remove_record(&zone, id)?;
        }
        Ok(())
    }

    fn remove_record(&self, zone: &str, id: u64) -> Result<(), DnsError> {
        self.api.call(Call::Delete, &format!("/domains/{zone}/records/{id}"), &[NO_SUCH_RECORD]).map(|_| ())
    }

    fn create_record(&self, zone: &str, name: &str, kind: &str, data: &str) -> Result<(), DnsError> {
        let record = json!({
            "type": kind,
            "name": relative(name, zone),
            "data": data,
            "ttl": RECORD_TTL_SECONDS,
        });
        self.api.call(Call::Post(&record), &format!("/domains/{zone}/records"), &[])?;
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

    /// The DigitalOcean domain that holds `domain`: the domain itself, or the nearest of its parents DigitalOcean has.
    fn zone(&self, domain: &str) -> Result<String, DnsError> {
        if let Some(name) = self.zones.lock().unwrap_or_else(PoisonError::into_inner).get(domain) {
            return Ok(name.clone());
        }
        let known = self.list_domains()?;
        let parents = domain.match_indices('.').filter_map(|(at, _)| domain.get(at + 1..));
        for candidate in std::iter::once(domain).chain(parents).filter(|c| c.contains('.')) {
            if known.iter().any(|name| name == candidate) {
                self.zones
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(domain.to_owned(), candidate.to_owned());
                return Ok(candidate.to_owned());
            }
        }
        Err(DnsError::Refused(format!(
            "DigitalOcean has no domain holding {domain} that this token can see: add it, or give the token {SCOPES} on it"
        )))
    }

    fn list_domains(&self) -> Result<Vec<String>, DnsError> {
        let mut names = Vec::new();
        for page in 1..=MOST_PAGES {
            let at = page.to_string();
            let answer =
                self.api.call(Call::Get(&[("per_page", PAGE), ("page", at.as_str())]), "/domains", &[])?;
            let listed = answer.body.get("domains").and_then(Value::as_array).into_iter().flatten();
            for domain in listed {
                if let Some(name) = domain.get("name").and_then(Value::as_str) {
                    names.push(lowercase(name));
                }
            }
            if !answer.next_page {
                return Ok(names);
            }
        }
        Err(endless("the account's domains"))
    }

    /// Every name in the domain with its records, reading every page.
    fn every_name(&self, zone: &str) -> Result<BTreeMap<String, Vec<Record>>, DnsError> {
        let mut names: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        for record in self.list_records(zone, None)? {
            names.entry(record.name.clone()).or_default().push(record);
        }
        Ok(names)
    }

    /// The records at `name` in `zone`.
    fn records_at(&self, zone: &str, name: &str) -> Result<Vec<Record>, DnsError> {
        self.list_records(zone, Some(name))
    }

    fn list_records(&self, zone: &str, name: Option<&str>) -> Result<Vec<Record>, DnsError> {
        let mut records = Vec::new();
        for page in 1..=MOST_PAGES {
            let at = page.to_string();
            let mut query = vec![("per_page", PAGE), ("page", at.as_str())];
            query.extend(name.map(|name| ("name", name)));
            let path = format!("/domains/{zone}/records");
            let answer = self.api.call(Call::Get(&query), &path, &[])?;
            let listed = answer.body.get("domain_records").and_then(Value::as_array).into_iter().flatten();
            for raw in listed {
                if let Some(record) = Record::read(raw, zone)
                    && name.is_none_or(|wanted| record.name == wanted)
                {
                    records.push(record);
                }
            }
            if !answer.next_page {
                return Ok(records);
            }
        }
        Err(endless(&format!("{zone}'s records")))
    }
}

/// The refusal of a listing that always has another page.
fn endless(what: &str) -> DnsError {
    DnsError::Unavailable(format!("DigitalOcean listed more than {MOST_PAGES} pages of {what}"))
}

impl Record {
    /// Whether this is the TXT record that says the name is Weft's.
    fn is_mark(&self) -> bool {
        self.kind == "TXT" && self.data == MARK
    }

    fn read(record: &Value, zone: &str) -> Option<Self> {
        let text = |key: &str| record.get(key).and_then(Value::as_str);
        let id = record.get("id").and_then(Value::as_u64)?;
        let kind = text("type")?.to_owned();
        let data = text("data")?.to_owned();
        let relative_name = text("name")?;
        let name = fqdn(relative_name, zone);
        (!kind.is_empty() && !data.is_empty()).then_some(Self { id, kind, name, data })
    }
}

fn is_ours(records: &[Record]) -> bool {
    records.iter().any(Record::is_mark)
}

fn addresses(records: &[Record]) -> BTreeSet<IpAddr> {
    records
        .iter()
        .filter(|r| matches!(r.kind.as_str(), "A" | "AAAA"))
        .filter_map(|r| r.data.parse().ok())
        .collect()
}

/// The relative label DigitalOcean wants for `name` under `zone` (`@` for the apex).
pub(crate) fn relative(name: &str, zone: &str) -> String {
    if name == zone {
        "@".to_owned()
    } else if let Some(rest) = name.strip_suffix(&format!(".{zone}")) {
        rest.to_owned()
    } else {
        name.to_owned()
    }
}

/// A FQDN from DigitalOcean's relative name under `zone`.
pub(crate) fn fqdn(relative: &str, zone: &str) -> String {
    match relative {
        "@" | "" => lowercase(zone),
        name if name.eq_ignore_ascii_case(zone) || name.ends_with(&format!(".{zone}")) => lowercase(name),
        name => lowercase(&format!("{name}.{zone}")),
    }
}

/// A DNS name as Weft keeps it: no space around it, no final dot, lowercase.
pub(crate) fn lowercase(name: &str) -> String {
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
#[cfg(feature = "digitalocean")]
#[path = "zone_tests.rs"]
mod zone_tests;
