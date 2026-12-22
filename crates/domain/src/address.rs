//! Which addresses are on the public internet: what may be reached for a team (its bucket, its servers, its apps and
//! remote images, decision 0111), and what Weft's domains may point at (decision 0050).

// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Whether `ip` is on the public internet, somewhere another person's server may be: not loopback, private, link-local
/// (a cloud's metadata service is there), shared, multicast, reserved, documentation space, or any other block IANA's
/// special-purpose registries keep. An address that carries an IPv4 one in it, which a network may translate to that,
/// is judged by the one it carries.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => carried(v6).map_or_else(|| public_v6(v6), public_v4),
    }
}

/// The IPv4 blocks of IANA's special-purpose registry that are not globally reachable, and multicast.
const KEPT_V4: [(Ipv4Addr, u32); 15] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),       // This network.
    (Ipv4Addr::new(10, 0, 0, 0), 8),      // Private.
    (Ipv4Addr::new(100, 64, 0, 0), 10),   // Shared: carrier-grade NAT.
    (Ipv4Addr::new(127, 0, 0, 0), 8),     // Loopback.
    (Ipv4Addr::new(169, 254, 0, 0), 16),  // Link-local: a cloud's metadata service.
    (Ipv4Addr::new(172, 16, 0, 0), 12),   // Private.
    (Ipv4Addr::new(192, 0, 0, 0), 24),    // IETF protocol assignments: some clouds' metadata too.
    (Ipv4Addr::new(192, 0, 2, 0), 24),    // Documentation.
    (Ipv4Addr::new(192, 88, 99, 0), 24),  // 6to4 relays, given up.
    (Ipv4Addr::new(192, 168, 0, 0), 16),  // Private.
    (Ipv4Addr::new(198, 18, 0, 0), 15),   // Benchmarking.
    (Ipv4Addr::new(198, 51, 100, 0), 24), // Documentation.
    (Ipv4Addr::new(203, 0, 113, 0), 24),  // Documentation.
    (Ipv4Addr::new(224, 0, 0, 0), 4),     // Multicast.
    (Ipv4Addr::new(240, 0, 0, 0), 4),     // Reserved, broadcast among them.
];

/// All the IPv6 space IANA has given out to be reached: whatever is outside it is private, local, or nobody's yet.
const GLOBAL_V6: (Ipv6Addr, u32) = (Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0), 3);

/// The blocks within it that are kept for something else.
const KEPT_V6: [(Ipv6Addr, u32); 3] = [
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23), // IETF protocol assignments: Teredo, benchmarking, ORCHIDs.
    (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32), // Documentation.
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20), // Documentation.
];

/// The blocks whose addresses carry an IPv4 one, and how many bits from the right end it stands.
const CARRIES_V4: [(Ipv6Addr, u32, u32); 3] = [
    (Ipv6Addr::new(0, 0, 0, 0, 0, 0xffff, 0, 0), 96, 0), // An IPv4 address written as IPv6.
    (Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0), 96, 0), // NAT64: what an IPv6-only network's DNS makes of one.
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16, 80),   // 6to4.
];

fn public_v4(ip: Ipv4Addr) -> bool {
    !KEPT_V4.iter().any(|(block, bits)| (ip.to_bits() ^ block.to_bits()).leading_zeros() >= *bits)
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let within = |(block, bits): (Ipv6Addr, u32)| (ip.to_bits() ^ block.to_bits()).leading_zeros() >= bits;
    within(GLOBAL_V6) && !KEPT_V6.into_iter().any(within)
}

/// The IPv4 address `ip` carries, where its block is one that translates to it.
fn carried(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let bits = ip.to_bits();
    let (_, _, right) =
        CARRIES_V4.iter().find(|(block, most, _)| (bits ^ block.to_bits()).leading_zeros() >= *most)?;
    u32::try_from((bits >> right) & u128::from(u32::MAX)).ok().map(Ipv4Addr::from_bits)
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
