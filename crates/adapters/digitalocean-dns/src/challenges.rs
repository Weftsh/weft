//! The values of DNS-01 challenges in DigitalOcean (decision 0101): a TXT record holding `CHALLENGE_MARK` at
//! the challenge name, and one TXT record per value beside it. Weft reads and removes only those values when
//! the mark is there, and leaves any other TXT record at the name as it is. Several control planes may add
//! values at once: each value is a record of its own.

use std::collections::BTreeSet;

use serde_json::json;
use weft_domain::{Challenges, RECORD_TTL_SECONDS, is_challenge_name, is_challenge_value};
use weft_ports::DnsError;

use crate::Inner;
use crate::Record;
use crate::api::{Call, NO_SUCH_RECORD};
use crate::{KINDS, lowercase, relative};

/// The TXT value that marks a challenge name as Weft's.
pub const CHALLENGE_MARK: &str = "Kept by Weft: proves a certificate's name to its authority";

/// One of Weft's challenge value records.
struct Challenge {
    id: u64,
    name: String,
    value: String,
}

impl Inner {
    pub(crate) fn challenges(&self) -> Result<Challenges, DnsError> {
        let mut challenges = Challenges::new();
        let mut listed = BTreeSet::new();
        for domain in &self.domains {
            let zone = self.zone(domain)?;
            if !listed.insert(zone.clone()) {
                continue;
            }
            for (name, records) in self.every_name(&zone)? {
                let values = challenge_values(&records).unwrap_or_default();
                if is_challenge_name(&name) && self.domain_of(&name).is_some() && !values.is_empty() {
                    challenges.insert(name, values);
                }
            }
        }
        Ok(challenges)
    }

    pub(crate) fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        let zone = self.challenge_zone(name, value)?;
        let at = self.records_at(&zone, name)?;
        let Some(mut values) = challenge_values(&at) else {
            return Err(DnsError::Refused(format!(
                "{name} has records of its owner's in DigitalOcean: Weft leaves them as they are"
            )));
        };
        if !values.insert(value.to_owned()) {
            return Ok(());
        }
        if !at.iter().any(|r| r.kind == "TXT" && r.data == CHALLENGE_MARK) {
            self.create(&zone, name, "TXT", CHALLENGE_MARK)?;
        }
        self.create(&zone, name, "TXT", value)?;
        Ok(())
    }

    pub(crate) fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        let zone = self.challenge_zone(name, value)?;
        let at = self.records_at(&zone, name)?;
        let Some(values) = challenge_values(&at) else {
            return Ok(()); // Nothing of Weft's is there to take away.
        };
        if !values.contains(value) {
            return Ok(());
        }
        let wanted = lowercase(name);
        for challenge in at.iter().filter_map(Challenge::read) {
            if challenge.name == wanted && challenge.value == value {
                let path = format!("/domains/{zone}/records/{}", challenge.id);
                self.api.call(Call::Delete, &path, &[NO_SUCH_RECORD])?;
            }
        }
        if values.len() == 1 {
            for record in &at {
                if record.kind == "TXT" && record.data == CHALLENGE_MARK {
                    let path = format!("/domains/{zone}/records/{}", record.id);
                    self.api.call(Call::Delete, &path, &[NO_SUCH_RECORD])?;
                }
            }
        }
        Ok(())
    }

    fn challenge_zone(&self, name: &str, value: &str) -> Result<String, DnsError> {
        let domain = self.domain_of(name).filter(|_| is_challenge_name(name) && is_challenge_value(value));
        let domain = domain.ok_or_else(|| {
            DnsError::Refused(format!(
                "{name} {value:?} is not a DNS-01 challenge under Weft's domains ({})",
                self.domains.join(", ")
            ))
        })?;
        self.zone(domain)
    }

    fn create(&self, zone: &str, name: &str, kind: &str, data: &str) -> Result<(), DnsError> {
        let record = json!({
            "type": kind,
            "name": relative(name, zone),
            "data": data,
            "ttl": RECORD_TTL_SECONDS,
        });
        self.api.call(Call::Post(&record), &format!("/domains/{zone}/records"), &[])?;
        Ok(())
    }
}

/// The challenge values Weft keeps at a name (none there is an empty set), or `None` when the name has a
/// record of its owner's that a challenge cannot sit beside.
fn challenge_values(records: &[Record]) -> Option<BTreeSet<String>> {
    if records.iter().any(|r| r.kind == "CNAME") {
        return None;
    }
    let ours = records.iter().any(|r| r.kind == "TXT" && r.data == CHALLENGE_MARK);
    let foreign_txt =
        records.iter().any(|r| r.kind == "TXT" && r.data != CHALLENGE_MARK && Challenge::read(r).is_none());
    let foreign_kind = records.iter().any(|r| KINDS.contains(&r.kind.as_str()) && r.kind != "TXT");
    if !ours && (foreign_txt || foreign_kind) {
        return None;
    }
    if !ours {
        return Some(BTreeSet::new());
    }
    Some(records.iter().filter_map(Challenge::read).map(|c| c.value).collect())
}

impl Challenge {
    fn read(record: &Record) -> Option<Self> {
        let value = txt_value(&record.data)?;
        (record.kind == "TXT"
            && record.data != CHALLENGE_MARK
            && is_challenge_name(&record.name)
            && is_challenge_value(value))
        .then(|| Self { id: record.id, name: record.name.clone(), value: value.to_owned() })
    }
}

fn txt_value(data: &str) -> Option<&str> {
    let unquoted = data.strip_prefix('"').and_then(|c| c.strip_suffix('"')).unwrap_or(data);
    (!unquoted.is_empty()).then_some(unquoted)
}
