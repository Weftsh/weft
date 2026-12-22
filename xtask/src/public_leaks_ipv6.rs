//! The public IPv6 addresses a line names, and those the public-leaks gate lets it.

use std::net::Ipv6Addr;

/// The addresses of the public internet (`2000::/3`) a line names, but for documentation's and the known ones. A
/// path of Rust's or a time of day reads as none: it is not an address of that range, whole, with nothing beside it.
pub(crate) fn public_ipv6_literals(line: &str) -> Vec<String> {
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == ':' || c == '_'))
        .filter(|word| word.matches(':').count() > 1)
        .filter_map(|word| word.trim_end_matches(':').parse::<Ipv6Addr>().ok().or_else(|| word.parse().ok()))
        .filter(|ip| ip.segments().first().is_some_and(|first| first & 0xe000 == 0x2000))
        .filter(|ip| !allowed(ip))
        .map(|ip| ip.to_string())
        .collect()
}

fn allowed(ip: &Ipv6Addr) -> bool {
    ALLOWED.iter().any(|(net, bits, _)| {
        let mask = u128::MAX.checked_shl(128 - bits).unwrap_or(0);
        net.parse::<Ipv6Addr>().is_ok_and(|net| u128::from(net) & mask == u128::from(*ip) & mask)
    })
}

/// What docs and tests may name, and why. Prefer `2001:db8::/32` for a new one.
const ALLOWED: &[(&str, u32, &str)] = &[
    ("2001:db8::", 32, "documentation (RFC 3849)"),
    ("3fff::", 20, "documentation (RFC 9637)"),
    ("2606:4700::", 32, "Cloudflare's own, which it publishes (decision 0102)"),
    ("2a01:4f8::", 64, "the made-up servers of older tests, in a network Hetzner gives nobody"),
    ("2a01:4f9::", 64, "the same"),
];
