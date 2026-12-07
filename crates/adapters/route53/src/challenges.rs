//! The values of DNS-01 challenges in Route 53 (decision 0101): one TXT record set at each challenge name, holding
//! `CHALLENGE_MARK` and each value. Route 53 keeps a name's TXT records as one set, so a value is added or taken
//! away by one batch that deletes the set exactly as it was read and creates it as it should be. A set another
//! control plane changed meanwhile makes the batch fail whole, and the change is read and made again: two control
//! planes adding values at once never take one another's down (`specs/tla/DnsChallenges.tla`).

use std::collections::BTreeSet;

use weft_domain::{Challenges, RECORD_TTL_SECONDS, is_challenge_name, is_challenge_value};
use weft_ports::DnsError;

use crate::{Inner, RecordSet, Sets, batch};

/// The first value of every challenge's TXT set Weft keeps, quoted as TXT values are.
pub const CHALLENGE_MARK: &str = "\"Kept by Weft: proves a certificate's name to its authority\"";

/// How many times a change is read and made again before the next pass is left to make it.
const ATTEMPTS: usize = 5;

impl Inner {
    pub(crate) fn challenges(&self) -> Result<Challenges, DnsError> {
        let mut challenges = Challenges::new();
        let mut listed = BTreeSet::new();
        for domain in &self.domains {
            let id = self.zone(domain)?;
            if !listed.insert(id.clone()) {
                continue; // Another of Weft's domains is in the same zone, and its records are listed already.
            }
            for (name, sets) in self.every_name(&id)? {
                let values = values(&sets).unwrap_or_default();
                if is_challenge_name(&name) && self.domain_of(&name).is_some() && !values.is_empty() {
                    challenges.insert(name, values);
                }
            }
        }
        Ok(challenges)
    }

    pub(crate) fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.change_challenge(name, value, true)
    }

    pub(crate) fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        self.change_challenge(name, value, false)
    }

    /// Adds the value to the name's set (`adds`), or takes it away, reading the set again each time Route 53
    /// says it changed meanwhile.
    fn change_challenge(&self, name: &str, value: &str, adds: bool) -> Result<(), DnsError> {
        let domain = self.domain_of(name).filter(|_| is_challenge_name(name) && is_challenge_value(value));
        let domain = domain.ok_or_else(|| {
            DnsError::Refused(format!(
                "{name} {value:?} is not a DNS-01 challenge under Weft's domains ({})",
                self.domains.join(", ")
            ))
        })?;
        let zone = self.zone(domain)?;
        let path = format!("/2013-04-01/hostedzone/{zone}/rrset/");
        let mut why = None;
        for _ in 0..ATTEMPTS {
            let sets = self.sets_at(&zone, name)?;
            let mut values = match values(&sets) {
                Some(values) => values,
                None if !adds => return Ok(()), // Nothing of Weft's is there to take away.
                None => {
                    return Err(DnsError::Refused(format!(
                        "{name} has records of its owner's in Route 53: Weft leaves them as they are"
                    )));
                }
            };
            let changed = if adds { values.insert(value.to_owned()) } else { values.remove(value) };
            if !changed {
                return Ok(());
            }
            let mut changes: Vec<(&str, &str, RecordSet)> = Vec::new();
            if let Some(read) = sets.get("TXT") {
                changes.push(("DELETE", "TXT", read.clone()));
            }
            if !values.is_empty() {
                let quoted = values.iter().map(|value| format!("\"{value}\""));
                let values = std::iter::once(CHALLENGE_MARK.to_owned()).chain(quoted).collect();
                changes.push(("CREATE", "TXT", RecordSet { ttl: RECORD_TTL_SECONDS.to_string(), values }));
            }
            match self.api.change(&path, &batch(name, &changes))? {
                Ok(()) => return Ok(()),
                Err(refused) => why = Some(refused),
            }
        }
        Err(why
            .unwrap_or_else(|| DnsError::Unavailable(format!("Route 53 did not take the change to {name}"))))
    }
}

/// The values of Weft's challenge set at a name (none there is an empty set), or `None` when the name has a set
/// of its owner's that a TXT set cannot sit beside: TXT records without the mark, or a CNAME.
fn values(sets: &Sets) -> Option<BTreeSet<String>> {
    if sets.contains_key("CNAME") {
        return None;
    }
    let Some(set) = sets.get("TXT") else { return Some(BTreeSet::new()) };
    if !set.values.iter().any(|value| value == CHALLENGE_MARK) {
        return None;
    }
    let unquoted = set.values.iter().filter(|value| *value != CHALLENGE_MARK);
    let unquoted = unquoted.filter_map(|value| value.strip_prefix('"').and_then(|v| v.strip_suffix('"')));
    Some(unquoted.filter(|value| is_challenge_value(value)).map(str::to_owned).collect())
}
