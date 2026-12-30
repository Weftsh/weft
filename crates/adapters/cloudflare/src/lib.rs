//! `Dns` over Cloudflare's API (decision 0050), for an operator whose domains are Cloudflare zones: Weft's
//! names go into those zones as DNS-only A and AAAA records, each carrying `MARK` as its comment. Weft reads,
//! changes and removes only records with that mark; everything else in the zone is its owner's and stays as
//! it is. The token needs Zone → DNS → Edit on each zone, nothing more. The values of DNS-01 challenges are TXT
//! records of their own, marked `CHALLENGE_MARK` (`challenges.rs`).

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

use api::{Api, Call, IDENTICAL_RECORD, NO_SUCH_RECORD, blocking};
use challenges::Challenge;

pub use challenges::CHALLENGE_MARK;

/// Cloudflare's own API.
pub const API: &str = "https://api.cloudflare.com/client/v4";

/// The comment on every record Weft makes, which is how it knows its own (comments fit 100 characters on
/// every plan; tags do not).
pub const MARK: &str = "Kept by Weft: points an app's name at the servers that run it";

/// What `MARK` and `CHALLENGE_MARK` both begin with, by which one listing finds the records of both.
const WEFTS: &str = "Kept by Weft: ";

/// How many records a page of a list holds.
const PAGE: &str = "5000";

/// Publishes names under Weft's domains in the Cloudflare zones that hold them.
#[derive(Debug, Clone)]
pub struct Cloudflare {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    api: Api,
    /// Weft's domains, lowercase, longest first, so a name falls in the most specific one.
    domains: Vec<String>,
    /// Each domain's zone id, once found.
    zones: Mutex<BTreeMap<String, String>>,
}

/// One of Weft's records.
struct Record {
    id: String,
    name: String,
    address: IpAddr,
}

impl Cloudflare {
    /// Publishes names under `domains` with `token`, at Cloudflare's own API.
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

impl Dns for Cloudflare {
    /// For one user, whose other tools' calls count too: over it, every call is refused for five minutes.
    const ALLOWANCE: Option<Allowance> = Some(Allowance { calls: 1_200, within: Duration::from_secs(300) });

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
            for raw in self.marked(&id, WEFTS, None, None)? {
                if let Some(record) = Record::read(&raw).filter(|r| self.domain_of(&r.name).is_some()) {
                    found.names.entry(record.name).or_default().insert(record.address);
                } else if let Some(kept) = Challenge::read(&raw).filter(|c| self.domain_of(&c.name).is_some())
                {
                    found.challenges.entry(kept.name).or_default().insert(kept.value);
                }
            }
        }
        found.calls = self.api.calls().wrapping_sub(before);
        Ok(found)
    }

    /// Makes the records `addresses` lacks before removing those it no longer has, so a name moving between
    /// servers always resolves somewhere.
    fn publish(&self, name: &str, addresses: &BTreeSet<IpAddr>) -> Result<(), DnsError> {
        let domain = self.domain_of(name).ok_or_else(|| {
            DnsError::Refused(format!(
                "{name} is not a name under Weft's domains ({})",
                self.domains.join(", ")
            ))
        })?;
        let zone = self.zone(domain)?;
        let mut kept = BTreeSet::new();
        let mut extra = Vec::new();
        for record in self.ours(&zone, name)? {
            match addresses.contains(&record.address) && kept.insert(record.address) {
                true => {}
                false => extra.push(record.id),
            }
        }
        for address in addresses.difference(&kept) {
            let kind = if address.is_ipv4() { "A" } else { "AAAA" };
            let record = json!({"type": kind, "name": name, "content": address.to_string(), "ttl": RECORD_TTL_SECONDS,
                                "proxied": false, "comment": MARK});
            self.api.call(Call::Post(&record), &format!("/zones/{zone}/dns_records"), &[IDENTICAL_RECORD])?;
        }
        for id in extra {
            self.api.call(Call::Delete, &format!("/zones/{zone}/dns_records/{id}"), &[NO_SUCH_RECORD])?;
        }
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

    /// The id of the zone that holds `domain`: the domain itself, or the nearest of its parents Cloudflare has.
    fn zone(&self, domain: &str) -> Result<String, DnsError> {
        if let Some(id) = self.zones.lock().unwrap_or_else(PoisonError::into_inner).get(domain) {
            return Ok(id.clone());
        }
        let parents = domain.match_indices('.').filter_map(|(at, _)| domain.get(at + 1..));
        for candidate in std::iter::once(domain).chain(parents).filter(|c| c.contains('.')) {
            let answer = self.api.call(Call::Get(&[("name", candidate)]), "/zones", &[])?;
            let found = answer.result.as_array().into_iter().flatten().find(|zone| {
                zone.get("name").and_then(Value::as_str).is_some_and(|name| lowercase(name) == candidate)
            });
            if let Some(id) = found.and_then(|zone| zone.get("id")).and_then(Value::as_str) {
                self.zones
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(domain.to_owned(), id.to_owned());
                return Ok(id.to_owned());
            }
        }
        Err(DnsError::Refused(format!(
            "Cloudflare has no zone holding {domain} that this token can see: add it, or give the token Zone → DNS → Edit on it"
        )))
    }

    /// Weft's address records in `zone` at `name`.
    fn ours(&self, zone: &str, name: &str) -> Result<Vec<Record>, DnsError> {
        let listed = self.marked(zone, MARK, None, Some(name))?;
        Ok(listed.iter().filter_map(Record::read).filter(|record| record.name == name).collect())
    }

    /// The records in `zone` whose comment begins with `mark`, of `kind` and at `name` alone when given, reading every
    /// page.
    fn marked(
        &self,
        zone: &str,
        mark: &str,
        kind: Option<&str>,
        name: Option<&str>,
    ) -> Result<Vec<Value>, DnsError> {
        let mut records = Vec::new();
        for page in 1..=MOST_PAGES {
            let at = page.to_string();
            let mut query = vec![("comment.startswith", mark), ("per_page", PAGE), ("page", at.as_str())];
            query.extend(kind.map(|kind| ("type", kind)));
            query.extend(name.map(|name| ("name.exact", name)));
            let answer = self.api.call(Call::Get(&query), &format!("/zones/{zone}/dns_records"), &[])?;
            records.extend(answer.result.as_array().into_iter().flatten().cloned());
            if page >= answer.pages {
                return Ok(records);
            }
        }
        Err(DnsError::Unavailable(format!(
            "Cloudflare listed more than {MOST_PAGES} pages of {zone}'s records"
        )))
    }
}

impl Record {
    /// A record of Weft's (an A or AAAA record carrying the mark), or nothing for anything else.
    fn read(record: &Value) -> Option<Self> {
        let text = |key: &str| record.get(key).and_then(Value::as_str);
        let address: IpAddr = text("content")?.parse().ok()?;
        let kind_matches = matches!((text("type")?, address), ("A", IpAddr::V4(_)) | ("AAAA", IpAddr::V6(_)));
        let (id, name) = (text("id")?, text("name")?);
        (kind_matches && text("comment")? == MARK && !id.is_empty()).then(|| Self {
            id: id.to_owned(),
            name: lowercase(name),
            address,
        })
    }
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
#[cfg(feature = "cloudflare")]
#[path = "zone_tests.rs"]
mod zone_tests;
