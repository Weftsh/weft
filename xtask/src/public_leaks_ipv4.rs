//! The IPv4 addresses a line names, and those the public-leaks gate lets it.

/// The public IPv4 addresses a line names, in each way this repository and the clouds write one: dotted, alone or as
/// the labels a name starts with (`a.b.c.d.sslip.io`); with dashes as one label (`a-b-c-d.sslip.io`, `ip-a-b-c-d`); and
/// as the four numbers Rust's address types are made of.
pub(crate) fn public_ipv4_literals(line: &str) -> Vec<String> {
    let bytes = line.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        // A number inside a word or a longer dotted run is no address's first octet.
        let within = |p: u8| p.is_ascii_alphanumeric() || p == b'.';
        let starts = bytes.get(i).is_some_and(u8::is_ascii_digit)
            && !i.checked_sub(1).and_then(|p| bytes.get(p)).is_some_and(|p| within(*p));
        let read = starts.then(|| dotted(bytes, i).or_else(|| dashed(line, i))).flatten();
        match read {
            Some((ip, end)) => {
                found.push(ip);
                i = end;
            }
            None => i += 1,
        }
    }
    for of in ["IpAddr::from([", "Ipv4Addr::from([", "Ipv4Addr::new("] {
        found.extend(line.match_indices(of).filter_map(|(at, _)| {
            // `Ipv4Addr::from([` holds no `IpAddr::from([`, so none is found twice.
            let numbers = line.get(at + of.len()..)?;
            let mut octets = numbers.split([',', ']', ')']).map(|n| n.trim().parse::<u8>());
            Some([octets.next()?.ok()?, octets.next()?.ok()?, octets.next()?.ok()?, octets.next()?.ok()?])
        }));
    }
    found.iter().filter(|ip| !ipv4_allowed(ip)).map(|[a, b, c, d]| format!("{a}.{b}.{c}.{d}")).collect()
}

/// Four octets between dots at `at`, and where they end. Another number after them makes it a version or an OID; a
/// letter after a dot is the next label of a name.
fn dotted(bytes: &[u8], at: usize) -> Option<([u8; 4], usize)> {
    let (ip, end) = read_ipv4(bytes, at, b'.')?;
    let after = |n: usize| bytes.get(end + n).copied();
    let longer = after(0).is_some_and(|b| b.is_ascii_alphanumeric())
        || (after(0) == Some(b'.') && after(1).is_some_and(|b| b.is_ascii_digit()));
    (!longer).then_some((ip, end))
}

/// Four octets between dashes at `at` that end a host's own label, before a dot and a letter, or after `ip-`.
fn dashed(line: &str, at: usize) -> Option<([u8; 4], usize)> {
    let bytes = line.as_bytes();
    let (ip, end) = read_ipv4(bytes, at, b'-')?;
    let after = |n: usize| bytes.get(end + n).copied();
    let named = after(0) == Some(b'.') && after(1).is_some_and(|b| b.is_ascii_alphabetic());
    let clouds = line.get(..at).is_some_and(|before| before.ends_with("ip-"))
        && !after(0).is_some_and(|b| b.is_ascii_alphanumeric());
    (clouds || named).then_some((ip, end))
}

fn read_ipv4(bytes: &[u8], at: usize, between: u8) -> Option<([u8; 4], usize)> {
    let mut octets = [0u8; 4];
    let mut pos = at;
    for (n, octet) in octets.iter_mut().enumerate() {
        let (value, next) = read_octet(bytes, pos)?;
        *octet = value;
        pos = next;
        if n < 3 {
            if bytes.get(pos).copied() != Some(between) {
                return None;
            }
            pos += 1;
        }
    }
    Some((octets, pos))
}

fn read_octet(bytes: &[u8], at: usize) -> Option<(u8, usize)> {
    let start = at;
    let mut value: u32 = 0;
    let mut len = 0;
    while let Some(b) = bytes.get(at + len).copied() {
        if !b.is_ascii_digit() {
            break;
        }
        value = value * 10 + u32::from(b - b'0');
        len += 1;
        if len > 3 || value > 255 {
            return None;
        }
    }
    if len == 0 {
        return None;
    }
    if len > 1 && bytes.get(start).copied() == Some(b'0') {
        return None;
    }
    Some((value as u8, at + len))
}

pub(crate) fn ipv4_allowed(ip: &[u8; 4]) -> bool {
    let [a, b, c, d] = *ip;
    if is_non_public_ipv4(a, b, c) {
        return true;
    }
    let text = format!("{a}.{b}.{c}.{d}");
    if ALLOWED_PUBLIC_IPV4.contains(&text.as_str()) {
        return true;
    }
    let value = u32_ip(a, b, c, d);
    ALLOWED_PUBLIC_CIDRS.iter().any(|&(base, bits)| {
        let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
        value & mask == base & mask
    })
}

/// Where nobody's server is: private, for documentation, or kept by IANA for something else ("this network", protocol
/// assignments, the old 6to4 relays, benchmarks, multicast, and what is above it), as `weft_domain::is_public` judges.
fn is_non_public_ipv4(a: u8, b: u8, c: u8) -> bool {
    a == 0
        || a >= 224
        || a == 127
        || a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 169 && b == 254)
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
}

/// Well-known public IPv4 literals allowed in docs/tests (DNS resolvers, vendor fixtures, version-shaped
/// strings that also parse as IPv4). Prefer RFC 5737 for new fixtures.
const ALLOWED_PUBLIC_IPV4: &[&str] = &[
    "1.1.1.1",
    "8.8.8.8",
    "8.8.4.4",
    "9.9.9.9",
    "93.184.216.34",
    "1.2.3.4",
    "22.11.0.1",
    "6.6.6.6",
    "76.76.21.21",
    "76.76.21.98",
    "216.198.79.1",
    "216.198.79.65",
    "140.82.112.0",
    "140.82.112.1",
    "198.51.101.0",
    "198.51.101.1",
    // The address Azure's machines ask their host at: what a build must not reach (decision 0179).
    "168.63.129.16",
    // The addresses right beside a reserved block, and the anycast services inside IANA's list of them, which the
    // domain's judge of public addresses is tested at (`crates/domain/src/address_tests.rs`).
    "9.255.255.255",
    "11.0.0.0",
    "100.63.255.255",
    "100.128.0.0",
    "169.253.255.255",
    "172.15.255.255",
    "172.32.0.0",
    "192.0.1.0",
    "192.31.196.1",
    "192.52.193.1",
    "192.175.48.1",
    "198.17.255.255",
    "198.20.0.0",
    "223.255.255.255",
];

/// CIDR ranges of public IPv4 that docs/tests may use: the repo's conventional fake public server block
/// (95.217.0.0/24) and Cloudflare's published IPv4 ranges (decision 0102).
const ALLOWED_PUBLIC_CIDRS: &[(u32, u8)] = &[
    (u32_ip(95, 217, 0, 0), 24),
    (u32_ip(173, 245, 48, 0), 20),
    (u32_ip(103, 21, 244, 0), 22),
    (u32_ip(103, 22, 200, 0), 22),
    (u32_ip(103, 31, 4, 0), 22),
    (u32_ip(141, 101, 64, 0), 18),
    (u32_ip(108, 162, 192, 0), 18),
    (u32_ip(190, 93, 240, 0), 20),
    (u32_ip(188, 114, 96, 0), 20),
    (u32_ip(197, 234, 240, 0), 22),
    (u32_ip(198, 41, 128, 0), 17),
    (u32_ip(162, 158, 0, 0), 15),
    (u32_ip(104, 16, 0, 0), 13),
    (u32_ip(104, 24, 0, 0), 14),
    (u32_ip(172, 64, 0, 0), 13),
    (u32_ip(131, 0, 72, 0), 22),
];

const fn u32_ip(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}
