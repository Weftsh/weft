//! The values of DNS-01 challenges in Cloudflare (decision 0101): one TXT record per value at the challenge name,
//! carrying `CHALLENGE_MARK` as its comment, so Weft reads and removes only its own and leaves any other TXT
//! record at the name as it is. Several control planes may add values at once: each value is a record of its
//! own, so adding one never touches another's.

use serde_json::{Value, json};
use weft_domain::{RECORD_TTL_SECONDS, is_challenge_name, is_challenge_value};
use weft_ports::DnsError;

use crate::Inner;
use crate::api::{Call, IDENTICAL_RECORD, NO_SUCH_RECORD};

/// The comment on every challenge record Weft makes.
pub const CHALLENGE_MARK: &str = "Kept by Weft: proves a certificate's name to its authority";

/// One of Weft's challenge records.
pub(crate) struct Challenge {
    id: String,
    pub(crate) name: String,
    pub(crate) value: String,
}

impl Inner {
    /// A record of its own for the value: Cloudflare says a record the same as one there is there already.
    pub(crate) fn add_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        let zone = self.challenge_zone(name, value)?;
        let record = json!({"type": "TXT", "name": name, "content": format!("\"{value}\""),
                            "ttl": RECORD_TTL_SECONDS, "comment": CHALLENGE_MARK});
        self.api.call(Call::Post(&record), &format!("/zones/{zone}/dns_records"), &[IDENTICAL_RECORD])?;
        Ok(())
    }

    /// Removes every record of Weft's at `name` that holds the value, and nothing else.
    pub(crate) fn remove_challenge(&self, name: &str, value: &str) -> Result<(), DnsError> {
        let zone = self.challenge_zone(name, value)?;
        for challenge in self.challenge_records(&zone, name)? {
            if challenge.value == value {
                let path = format!("/zones/{zone}/dns_records/{}", challenge.id);
                self.api.call(Call::Delete, &path, &[NO_SUCH_RECORD])?;
            }
        }
        Ok(())
    }

    /// The zone a challenge goes in, or the refusal for a name or a value no challenge has.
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

    /// Weft's challenge records in `zone` at `name`.
    fn challenge_records(&self, zone: &str, name: &str) -> Result<Vec<Challenge>, DnsError> {
        let listed = self.marked(zone, CHALLENGE_MARK, Some("TXT"), Some(name))?;
        Ok(listed.iter().filter_map(Challenge::read).filter(|challenge| challenge.name == name).collect())
    }
}

impl Challenge {
    /// A challenge record of Weft's: a TXT record carrying the mark, at a challenge name, holding one value.
    pub(crate) fn read(record: &Value) -> Option<Self> {
        let text = |key: &str| record.get(key).and_then(Value::as_str);
        let content = text("content")?;
        // Cloudflare gives TXT content as quoted strings, and older records as they were written.
        let value = content.strip_prefix('"').and_then(|c| c.strip_suffix('"')).unwrap_or(content);
        let (id, name) = (text("id")?, crate::lowercase(text("name")?));
        let ours = text("type")? == "TXT" && text("comment")? == CHALLENGE_MARK && !id.is_empty();
        (ours && is_challenge_name(&name) && is_challenge_value(value)).then(|| Self {
            id: id.to_owned(),
            name,
            value: value.to_owned(),
        })
    }
}
