//! What the name server answers for: the domains whose names Weft gives out, and the name servers a
//! resolver is told hold them.

use hickory_proto::rr::Name;

/// The domains this server is the authority for, and the names of the servers that answer for them (its NS
/// records, and the first of them in its SOA).
#[derive(Debug, Clone)]
pub struct Authority {
    /// Longest first, so a previews domain under the platform domain is found before it.
    pub(crate) domains: Vec<Domain>,
    pub(crate) nameservers: Vec<Name>,
    /// The first of them, which the SOA names.
    pub(crate) primary: Name,
}

#[derive(Debug, Clone)]
pub(crate) struct Domain {
    /// Lowercase, with no trailing dot: what query names are compared with.
    pub(crate) text: String,
    pub(crate) name: Name,
    /// Where the zone's owner is written to: `hostmaster.<domain>`, as is the custom.
    pub(crate) hostmaster: Name,
}

/// Why a name server could not be set up.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthorityError {
    #[error("`{0}` is not a domain name")]
    NotAName(String),
    #[error("a name server needs a domain to answer for and the name of at least one name server")]
    Nothing,
    #[error(
        "the name server {nameserver} is inside {domain}, which this server answers for: name it in another \
         domain, whose DNS keeps its address"
    )]
    InsideItsOwnZone { nameserver: String, domain: String },
}

impl Authority {
    /// The authority for `domains`, held by the servers named `nameservers`. A name server may not be named
    /// inside a domain it answers for: its address would have to be in the zone it serves (glue), which only
    /// the operator's registrar can hold.
    pub fn new(domains: &[&str], nameservers: &[&str]) -> Result<Self, AuthorityError> {
        let mut parsed: Vec<Domain> = Vec::new();
        for domain in domains {
            let text = lowercase(domain);
            if text.is_empty() {
                return Err(AuthorityError::NotAName((*domain).to_owned()));
            }
            if parsed.iter().any(|d| d.text == text) {
                continue;
            }
            let name = fqdn(&text)?;
            let hostmaster = fqdn(&format!("hostmaster.{text}"))?;
            parsed.push(Domain { text, name, hostmaster });
        }
        let mut servers = Vec::new();
        for nameserver in nameservers {
            let text = lowercase(nameserver);
            if let Some(domain) =
                parsed.iter().find(|d| text == d.text || text.ends_with(&format!(".{}", d.text)))
            {
                return Err(AuthorityError::InsideItsOwnZone {
                    nameserver: text,
                    domain: domain.text.clone(),
                });
            }
            servers.push(fqdn(&text)?);
        }
        let Some(primary) = servers.first().cloned() else { return Err(AuthorityError::Nothing) };
        if parsed.is_empty() {
            return Err(AuthorityError::Nothing);
        }
        parsed.sort_by_key(|d| std::cmp::Reverse(d.text.len()));
        Ok(Self { domains: parsed, nameservers: servers, primary })
    }

    /// The domain `name` (lowercase, no trailing dot) falls in, if any: the longest that holds it.
    pub(crate) fn domain_of(&self, name: &str) -> Option<&Domain> {
        self.domains
            .iter()
            .find(|d| name == d.text || name.strip_suffix(&d.text).is_some_and(|r| r.ends_with('.')))
    }
}

/// `name` as names are compared here: lowercase, with no trailing dot.
pub(crate) fn lowercase(name: &str) -> String {
    name.trim().trim_end_matches('.').to_ascii_lowercase()
}

fn fqdn(text: &str) -> Result<Name, AuthorityError> {
    let mut name = Name::from_ascii(text).map_err(|_| AuthorityError::NotAName(text.to_owned()))?;
    if name.num_labels() == 0 {
        return Err(AuthorityError::NotAName(text.to_owned()));
    }
    name.set_fqdn(true);
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_name_server_named_inside_the_zone_it_serves() {
        let error = Authority::new(&["weft.app"], &["ns1.weft.app"]).unwrap_err();
        assert_eq!(
            error,
            AuthorityError::InsideItsOwnZone { nameserver: "ns1.weft.app".into(), domain: "weft.app".into() }
        );
        assert!(Authority::new(&["weft.app", "weft.page"], &["ns1.weft.sh", "ns2.weft.sh"]).is_ok());
    }

    #[test]
    fn needs_a_domain_and_a_name_server_and_names_for_both() {
        assert_eq!(Authority::new(&[], &["ns1.weft.sh"]).unwrap_err(), AuthorityError::Nothing);
        assert_eq!(Authority::new(&["weft.app"], &[]).unwrap_err(), AuthorityError::Nothing);
        assert!(matches!(Authority::new(&["."], &["ns1.weft.sh"]), Err(AuthorityError::NotAName(_))));
        assert!(matches!(Authority::new(&["weft app"], &["ns1.weft.sh"]), Err(AuthorityError::NotAName(_))));
    }

    #[test]
    fn finds_a_previews_domain_under_the_platform_domain_before_the_platform_domain() {
        let authority = Authority::new(&["weft.app", "preview.weft.app"], &["ns1.weft.sh"]).unwrap();
        let domain = |name| authority.domain_of(name).map(|d| d.text.as_str());
        assert_eq!(domain("main--shop.preview.weft.app"), Some("preview.weft.app"));
        assert_eq!(domain("shop.weft.app"), Some("weft.app"));
        assert_eq!(domain("preview.weft.app"), Some("preview.weft.app"));
        assert_eq!(domain("notweft.app"), None);
        assert_eq!(domain("example.com"), None);
    }
}
