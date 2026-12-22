//! IPv4 literal detection and allowlists for the public-leaks gate.

/// Public IPv4 literals on a line that are not private, documentation, or allowlisted.
pub(crate) fn public_ipv4_literals(line: &str) -> Vec<String> {
    let mut found = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(b) = bytes.get(i).copied() else { break };
        if !b.is_ascii_digit() {
            i += 1;
            continue;
        }
        let prev = i.checked_sub(1).and_then(|p| bytes.get(p).copied());
        if prev.is_some_and(|p| p.is_ascii_alphanumeric() || p == b'.') {
            i += 1;
            continue;
        }
        if let Some((ip, mut end)) = read_ipv4(bytes, i) {
            // Trailing `.` is a boundary (FQDN / sentence), not another octet.
            if bytes.get(end).copied() == Some(b'.') {
                let after_dot = bytes.get(end + 1).copied();
                if after_dot.is_none_or(|b| !b.is_ascii_digit()) {
                    end += 1;
                } else {
                    i += 1;
                    continue;
                }
            }
            let after = bytes.get(end).copied();
            if after.is_some_and(|b| b.is_ascii_alphanumeric()) {
                i += 1;
                continue;
            }
            if !ipv4_allowed(&ip) {
                found.push(format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3]));
            }
            i = end;
            continue;
        }
        i += 1;
    }
    found
}

fn read_ipv4(bytes: &[u8], at: usize) -> Option<([u8; 4], usize)> {
    let mut octets = [0u8; 4];
    let mut pos = at;
    for (n, octet) in octets.iter_mut().enumerate() {
        let (value, next) = read_octet(bytes, pos)?;
        *octet = value;
        pos = next;
        if n < 3 {
            if bytes.get(pos).copied() != Some(b'.') {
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
    if is_non_public_ipv4(a, b, c, d) {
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

fn is_non_public_ipv4(a: u8, b: u8, c: u8, d: u8) -> bool {
    (a == 0 && b == 0 && c == 0 && d == 0)
        || (a == 255 && b == 255 && c == 255 && d == 255)
        || a == 255
        || a == 127
        || a == 10
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 168)
        || (a == 169 && b == 254)
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 2)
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
    "0.0.0.1",
    "6.6.6.6",
    // Azure's WireServer, the one metadata service at a public address (decision 0179).
    "168.63.129.16",
    "76.76.21.21",
    "76.76.21.98",
    "216.198.79.1",
    "216.198.79.65",
    "140.82.112.0",
    "140.82.112.1",
    "198.51.101.0",
    "198.51.101.1",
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
