//! A domain a team brings for a project's production: a real DNS name, never one of the platform's own.

use std::fmt;

/// The most custom domains one project has. Each is a certificate its router keeps, and a lookup and a handshake each
/// time where it stands is read, so without a most one project's reads are as heavy as its owner likes.
pub const MOST_DOMAINS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainError {
    #[error("`{0}` is not a domain name such as www.example.com")]
    Invalid(String),
    #[error("{0} is one of the platform's own domains: projects get those by name")]
    Platform(String),
}

/// Whether `name` is a host's name as DNS and certificates have them: labels of letters, digits and hyphens.
pub(crate) fn is_hostname(name: &str) -> bool {
    let label_ok = |label: &str| {
        (1..=63).contains(&label.len())
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    name.len() <= 253 && name.split('.').all(label_ok)
}

/// A custom domain, lowercase, without a trailing dot: `www.example.com`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CustomDomain(String);

impl CustomDomain {
    /// Reads a domain, refusing anything that is not a DNS name of two labels or more, and anything at or
    /// under the platform's or the previews' domain, which would let one project answer for another.
    pub fn parse(text: &str, platform_domains: &[&str]) -> Result<Self, DomainError> {
        let domain = text.trim().trim_end_matches('.').to_ascii_lowercase();
        let invalid = || DomainError::Invalid(text.trim().to_owned());
        let last = domain.rsplit_once('.').map(|(_, tld)| tld);
        // The last label is a top-level domain: never all digits (that would be an IP address).
        if !is_hostname(&domain) || last.is_none_or(|tld| tld.chars().all(|c| c.is_ascii_digit())) {
            return Err(invalid());
        }
        let owned = platform_domains.iter().any(|platform| {
            let platform = platform.trim_end_matches('.').to_ascii_lowercase();
            domain == platform || domain.ends_with(&format!(".{platform}"))
        });
        if owned {
            return Err(DomainError::Platform(domain));
        }
        Ok(Self(domain))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The zone its owner keeps its DNS in: its registrable domain by the Public Suffix List (`shop.example` for
    /// `www.shop.example`, `shop.co.uk` for `www.shop.co.uk`; a top-level domain the list lacks counts as one
    /// label, as browsers count it), or the domain itself when it is a public suffix.
    pub fn zone(&self) -> &str {
        psl::domain_str(&self.0).unwrap_or(&self.0)
    }
}

impl fmt::Display for CustomDomain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORM: [&str; 2] = ["weft.sh", "weft.page"];

    #[test]
    fn reads_domains_lowercase_without_a_trailing_dot() {
        for (text, domain) in [
            ("www.example.com", "www.example.com"),
            ("WWW.Example.COM.", "www.example.com"),
            (" shop.co.uk ", "shop.co.uk"),
            ("xn--bcher-kva.example", "xn--bcher-kva.example"),
            ("a-b.example", "a-b.example"),
        ] {
            assert_eq!(CustomDomain::parse(text, &PLATFORM).unwrap().as_str(), domain, "{text}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_domain_name() {
        for text in [
            "localhost",
            "",
            ".",
            "exa mple.com",
            "-a.example",
            "a-.example",
            "a..example",
            "1.2.3.4",
            "*.example.com",
            "x_y.example",
            &format!("{}.com", "a".repeat(64)),
        ] {
            assert!(matches!(CustomDomain::parse(text, &PLATFORM), Err(DomainError::Invalid(_))), "{text}");
        }
    }

    #[test]
    fn knows_the_zone_each_domain_is_kept_in() {
        for (text, zone) in [
            ("www.example.com", "example.com"),
            ("example.com", "example.com"),
            ("a.b.shop.co.uk", "shop.co.uk"),
            ("shop.co.uk", "shop.co.uk"),
            ("www.shop.example", "shop.example"),
            ("me.github.io", "me.github.io"),
            ("co.uk", "co.uk"),
        ] {
            assert_eq!(CustomDomain::parse(text, &PLATFORM).unwrap().zone(), zone, "{text}");
        }
    }

    #[test]
    fn refuses_the_platforms_own_domains() {
        for text in ["weft.sh", "shop.weft.sh", "a.b.WEFT.SH", "main--shop.weft.page"] {
            assert!(matches!(CustomDomain::parse(text, &PLATFORM), Err(DomainError::Platform(_))), "{text}");
        }
        assert!(CustomDomain::parse("notweft.sh", &PLATFORM).is_ok());
    }
}
