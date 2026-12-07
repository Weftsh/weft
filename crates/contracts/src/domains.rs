//! Custom domains on the wire.

use serde::{Deserialize, Serialize};

/// The body of `domains.add`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AddDomain {
    pub domain: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DomainView {
    pub domain: String,
    /// Where production answers on it.
    pub url: String,
    /// The DNS record to make for it (decision 0064): one CNAME, or an A or AAAA record per address production is
    /// reached at; none while it needs an address and production runs nowhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<DomainRecord>,
    /// Where it stands, checked from outside as a visitor's browser finds it (decision 0098): `waiting` (DNS has no
    /// record for it), `elsewhere` (it points somewhere else), `certificate` (it points at production, whose
    /// certificate for it is not served yet), `live`, `http` (live over HTTP, under a name no public authority issues
    /// certificates for), `unchecked` (DNS gave no answer either way) or `cloudflare` (it resolves to Cloudflare,
    /// which Weft cannot see past; decision 0102). Left out where it was not checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// For `elsewhere`, what it points at (`Vercel (cname.vercel-dns.com)`); for `certificate` and `unchecked`, why;
    /// for `cloudflare`, why production serves no certificate for it yet, left out once it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_detail: Option<String>,
}

/// One record to make at the DNS provider that keeps a custom domain's zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DomainList {
    pub domains: Vec<DomainView>,
}

/// What `domains.remove` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DomainRemoved {
    pub domain: String,
    /// Whether the project had it.
    pub removed: bool,
}
