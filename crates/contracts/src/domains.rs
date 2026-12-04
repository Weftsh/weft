//! Custom domains on the wire.

use serde::{Deserialize, Serialize};

/// The body of `domains.add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddDomain {
    pub domain: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainView {
    pub domain: String,
    /// Where production answers on it.
    pub url: String,
    /// The DNS record to make for it (decision 0064): one CNAME, or an A or AAAA record per address production is
    /// reached at; none while it needs an address and production runs nowhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<DomainRecord>,
}

/// One record to make at the DNS provider that keeps a custom domain's zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainRecord {
    /// `CNAME`, `A` or `AAAA`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its name in its zone, as providers ask for it: `www` for www.shop.example, `@` for shop.example itself.
    pub name: String,
    /// The zone it goes in: the domain's registrable domain (`shop.example`).
    pub zone: String,
    /// What it points at: production's own name, or a server's address.
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainList {
    pub domains: Vec<DomainView>,
}

/// What `domains.remove` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainRemoved {
    pub domain: String,
    /// Whether the project had it.
    pub removed: bool,
}
