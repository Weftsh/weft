//! Stateless custom-domain readiness advice (decision 0064 / 0018). Pure: no DNS or TLS.

use serde::Serialize;
use weft_domain::{
    CustomDomain, DomainError, OurDomains, can_have_public_certificate, name_in_zone, points_by_address,
};

/// Weft's own names, no project's on any control plane. What apps answer under is each control plane's setting.
const WEFT: [&str; 2] = ["weft.sh", "weft.page"];

const SERVER: &str = "<server-public-ip>";

#[derive(Debug, Serialize)]
pub(super) struct CaaHint {
    pub tag: &'static str,
    pub value: &'static str,
}

#[derive(Debug, Serialize)]
pub(super) struct DnsHint {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub name: String,
    pub zone: String,
    pub value: String,
    pub note: &'static str,
}

#[derive(Debug, Serialize)]
pub(super) struct Recommended {
    pub dns: DnsHint,
    pub caa: Vec<CaaHint>,
}

#[derive(Debug, Serialize)]
pub(super) struct DomainAdvice {
    pub domain: String,
    pub zone: String,
    pub apex: bool,
    pub can_have_public_certificate: bool,
    pub recommended: Recommended,
    pub https: &'static str,
    pub looked_up: bool,
}

/// What `raw` needs to reach a project's production on a control plane that serves apps under `ours`, and publishes
/// their names in DNS or does not: the record `weft domains list` gives, with placeholders for what only it knows.
pub(super) fn advise(raw: &str, ours: OurDomains<'_>, published: bool) -> Result<DomainAdvice, String> {
    let [weft, page] = WEFT;
    let domain =
        CustomDomain::parse(raw, &[weft, page, ours.platform, ours.previews]).map_err(|e| match e {
            DomainError::Invalid(text) => format!("`{text}` is not a domain name such as www.example.com"),
            DomainError::Platform(text) => {
                format!("{text} is one of Weft's own domains: projects get those by name")
            }
        })?;
    let zone = domain.zone().to_owned();
    let apex = points_by_address(&domain, true);
    let (kind, value, note) = if apex {
        (
            "A",
            SERVER.to_owned(),
            "Apex names cannot be a CNAME. Point an A (and AAAA if you have IPv6) at the server that runs production. When production moves, update the record.",
        )
    } else if points_by_address(&domain, published) {
        (
            "A",
            SERVER.to_owned(),
            "This Weft does not publish its names in DNS, so the domain points at the server that runs production: an A record (and AAAA if you have IPv6). When production moves, update the record.",
        )
    } else {
        (
            "CNAME",
            format!("<project>-<scope>.{}", ours.platform),
            "The address your production answers at on Weft, which stays when production moves to another server. Add the domain to the project and weft domains list <project> prints this record with that address in it.",
        )
    };
    let public = can_have_public_certificate(domain.as_str());
    let (caa, https) = if public {
        (
            vec![
                CaaHint { tag: "issue", value: "letsencrypt.org" },
                CaaHint { tag: "issuewild", value: "letsencrypt.org" },
            ],
            "Weft issues certificates with Let's Encrypt over HTTP-01 once DNS points at the server. This tool never connects to your host.",
        )
    } else {
        (
            Vec::new(),
            "No public authority issues certificates for this name: its ending is reserved for tests and local networks. Weft serves it over HTTP only. This tool never connects to your host.",
        )
    };
    Ok(DomainAdvice {
        domain: domain.as_str().to_owned(),
        zone: zone.clone(),
        apex,
        can_have_public_certificate: public,
        recommended: Recommended {
            dns: DnsHint { kind, name: name_in_zone(&domain).to_owned(), zone, value, note },
            caa,
        },
        https,
        looked_up: false,
    })
}

#[cfg(test)]
#[path = "domain_advice_tests.rs"]
mod tests;
