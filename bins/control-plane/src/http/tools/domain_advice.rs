//! Stateless custom-domain readiness advice (decision 0064 / 0018). Pure: no DNS or TLS.

use serde::Serialize;
use weft_domain::{CustomDomain, DomainError, can_have_public_certificate, points_by_address};

/// Weft's own names, and the domain its hosted apps answer under (decision 0195).
const PLATFORM: [&str; 3] = ["weft.sh", "weft.cx", "weft.page"];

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
    pub value: &'static str,
    pub note: String,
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

pub(super) fn advise(raw: &str) -> Result<DomainAdvice, String> {
    let domain = CustomDomain::parse(raw, &PLATFORM).map_err(|e| match e {
        DomainError::Invalid(text) => format!("`{text}` is not a domain name such as www.example.com"),
        DomainError::Platform(text) => {
            format!("{text} is one of Weft's own domains: projects get those by name")
        }
    })?;
    let zone = domain.zone().to_owned();
    let apex = points_by_address(&domain, true);
    let name = if apex {
        "@".to_owned()
    } else {
        domain.as_str().strip_suffix(&zone).and_then(|rest| rest.strip_suffix('.')).unwrap_or("@").to_owned()
    };
    let (kind, value, note) = if apex {
        (
            "A",
            "<server-public-ip>",
            "Apex names cannot be a CNAME. Point an A (and AAAA if you have IPv6) at the server that runs production. When production moves, update the record.",
        )
    } else {
        (
            "CNAME",
            "<project>-<scope>.weft.cx",
            "The address your production answers at on Weft, which stays when production moves to another server. Add the domain to the project and weft domains list <project> prints this record with that address in it.",
        )
    };
    Ok(DomainAdvice {
        domain: domain.as_str().to_owned(),
        zone: zone.clone(),
        apex,
        can_have_public_certificate: can_have_public_certificate(domain.as_str()),
        recommended: Recommended {
            dns: DnsHint { kind, name, zone, value, note: note.to_owned() },
            caa: vec![
                CaaHint { tag: "issue", value: "letsencrypt.org" },
                CaaHint { tag: "issuewild", value: "letsencrypt.org" },
            ],
        },
        https: "Weft issues certificates with Let's Encrypt over HTTP-01 once DNS points at the server. This tool never connects to your host.",
        looked_up: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subdomain_gets_cname_advice() {
        let advice = advise("www.acme.io").unwrap();
        assert!(!advice.apex);
        assert_eq!(advice.recommended.dns.kind, "CNAME");
        assert_eq!(advice.recommended.dns.name, "www");
        assert_eq!(advice.zone, "acme.io");
        assert!(advice.can_have_public_certificate);
    }

    #[test]
    fn apex_gets_a_record_advice() {
        let advice = advise("acme.io").unwrap();
        assert!(advice.apex);
        assert_eq!(advice.recommended.dns.kind, "A");
        assert_eq!(advice.recommended.dns.name, "@");
    }

    #[test]
    fn refuses_platform_domain() {
        assert!(advise("shop.weft.sh").is_err());
        assert!(advise("shop-r7yy2576.weft.cx").is_err());
        assert!(advise("main--shop-r7yy2576.preview.weft.cx").is_err());
    }

    /// The tool sent people to `<project>.weft.sh`, where no app of theirs has answered since decision 0195.
    #[test]
    fn a_subdomain_points_where_a_projects_production_answers() {
        let dns = advise("www.acme.io").unwrap().recommended.dns;
        assert_eq!(dns.value, "<project>-<scope>.weft.cx");
        assert!(dns.note.contains("weft domains list <project>"), "{}", dns.note);
    }

    #[test]
    fn reserved_tld_cannot_have_public_cert() {
        let advice = advise("www.shop.example").unwrap();
        // `.example` is reserved — can_have_public_certificate is false
        assert!(!advice.can_have_public_certificate);
    }
}
