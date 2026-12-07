//! Cloudflare in front of a project's custom domains (decision 0102): the addresses Cloudflare reaches servers from,
//! and the visitor it names for a request it passed on.

use core::net::IpAddr;

use crate::ip_net::{IpNet, canonical};

/// The header Cloudflare names the visitor in, on every request it passes to a server.
pub const CONNECTING_IP: &str = "cf-connecting-ip";

/// The ranges Cloudflare reaches servers from, as it publishes them (cloudflare.com/ips-v4 and ips-v6). Cloudflare
/// announces a change ahead of making it; a release of the router carries it.
pub const RANGES: &[&str] = &[
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
    "2400:cb00::/32",
    "2606:4700::/32",
    "2803:f800::/32",
    "2405:b500::/32",
    "2405:8100::/32",
    "2a06:98c0::/29",
    "2c0f:f248::/32",
];

/// Whether `ip` is one of Cloudflare's.
pub fn is_cloudflare(ip: IpAddr) -> bool {
    let ip = canonical(ip);
    RANGES.iter().filter_map(|range| IpNet::parse(range).ok()).any(|net| net.contains(ip))
}

/// The visitor Cloudflare names in `connecting_ip`, believed only when the request reached Weft from one of
/// Cloudflare's addresses (`reached_from`); `None` from anyone else, or when the header does not read as an address.
pub fn visitor_named_by_cloudflare(reached_from: IpAddr, connecting_ip: Option<&str>) -> Option<IpAddr> {
    if !is_cloudflare(reached_from) {
        return None;
    }
    connecting_ip?.trim().parse::<IpAddr>().ok().map(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn every_range_reads() {
        for range in RANGES {
            assert!(IpNet::parse(range).is_ok(), "{range}");
        }
    }

    #[test]
    fn knows_cloudflare_by_its_addresses_alone() {
        assert!(is_cloudflare(ip("104.16.0.5")));
        assert!(is_cloudflare(ip("2606:4700::6810:84e5")));
        assert!(is_cloudflare(ip("::ffff:104.16.0.5")), "an IPv4 address written as IPv6");
        assert!(!is_cloudflare(ip("198.51.100.4")));
        assert!(!is_cloudflare(ip("2001:db8::1")));
    }

    #[test]
    fn believes_the_visitor_cloudflare_names_and_nobody_else() {
        assert_eq!(
            visitor_named_by_cloudflare(ip("104.16.0.5"), Some("198.51.100.4")),
            Some(ip("198.51.100.4"))
        );
        assert_eq!(
            visitor_named_by_cloudflare(ip("104.16.0.5"), Some(" 2001:db8::7 ")),
            Some(ip("2001:db8::7"))
        );
        assert_eq!(
            visitor_named_by_cloudflare(ip("203.0.113.7"), Some("198.51.100.4")),
            None,
            "not Cloudflare"
        );
        assert_eq!(visitor_named_by_cloudflare(ip("104.16.0.5"), Some("shop.example.com")), None);
        assert_eq!(visitor_named_by_cloudflare(ip("104.16.0.5"), None), None);
    }
}
