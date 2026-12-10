//! The PROXY protocol's second version (decision 0086), HAProxy's binary header: what an edge server's router writes
//! before the bytes of a connection it passes on, naming the visitor, and what the router it reaches reads before the
//! TLS that follows. Only TCP over IPv4 or IPv6 is written or believed; a header's extensions are skipped, but for the
//! one Weft's routers sign it with (`signed_pass`), which `extension` finds.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// The twelve bytes every header starts with. A TLS connection starts with 0x16, so the first byte tells them apart.
pub(crate) const SIGNATURE: [u8; 12] = *b"\r\n\r\n\0\r\nQUIT\n";

/// The signature, the version and command, the family, and the length of what follows.
const FIXED: usize = 16;

/// The most a header may say follows its fixed part: both addresses, and room for a sender's extensions.
const MOST_AFTER: usize = 512;

/// Version 2, and the connection is one the sender passes on for someone else.
const PROXY: u8 = 0x21;

/// Version 2, and the connection is one the sender made for itself (a health check): it names nobody.
const LOCAL: u8 = 0x20;

/// TCP over IPv4.
const TCP4: u8 = 0x11;

/// TCP over IPv6.
const TCP6: u8 = 0x21;

/// Bytes that start like a header but are not one this router takes.
#[derive(Debug, PartialEq, Eq)]
pub struct NotAHeader;

/// The header naming `visitor` as the connection's source and `local`, the address the visitor reached, as where it
/// was going. Both are written as IPv6 when either is.
pub fn header(visitor: SocketAddr, local: SocketAddr) -> Vec<u8> {
    let mut header = SIGNATURE.to_vec();
    header.push(PROXY);
    match (visitor.ip().to_canonical(), local.ip().to_canonical()) {
        (IpAddr::V4(source), IpAddr::V4(destination)) => {
            header.push(TCP4);
            header.extend_from_slice(&12_u16.to_be_bytes());
            header.extend_from_slice(&source.octets());
            header.extend_from_slice(&destination.octets());
        }
        (source, destination) => {
            header.push(TCP6);
            header.extend_from_slice(&36_u16.to_be_bytes());
            header.extend_from_slice(&v6(source).octets());
            header.extend_from_slice(&v6(destination).octets());
        }
    }
    header.extend_from_slice(&visitor.port().to_be_bytes());
    header.extend_from_slice(&local.port().to_be_bytes());
    header
}

/// `header` with one extension of `kind` added, whose value `value` makes from what the header says before it (as
/// `said` reads it back), so it can sign that.
pub(crate) fn with_extension(mut header: Vec<u8>, kind: u8, value: impl FnOnce(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let value = value(&said(&header).unwrap_or_default());
    let (Ok(length), Some(&[high, low])) = (u16::try_from(value.len()), header.get(14..FIXED)) else {
        return header;
    };
    let Some(after) =
        u16::from_be_bytes([high, low]).checked_add(3).and_then(|after| after.checked_add(length))
    else {
        return header;
    };
    header.splice(14..FIXED, after.to_be_bytes());
    header.push(kind);
    header.extend_from_slice(&length.to_be_bytes());
    header.extend_from_slice(&value);
    header
}

/// What a whole `header` says of the connection, as a signature covers it: its command, its family, and both
/// addresses and ports; none for bytes that are not such a header.
pub fn said(header: &[u8]) -> Option<Vec<u8>> {
    let (command, family) = (*header.get(12)?, *header.get(13)?);
    let addresses = header.get(FIXED..FIXED + addresses_of(family)?)?;
    Some([[command, family].as_slice(), addresses].concat())
}

/// The value of the first extension of `kind` in a whole `header`, as `read` took it; none when it has no such one.
pub fn extension(header: &[u8], kind: u8) -> Option<&[u8]> {
    let [high, low] = header.get(14..FIXED)?.try_into().ok()?;
    let end = FIXED + usize::from(u16::from_be_bytes([high, low]));
    let mut rest = header.get(FIXED + addresses_of(*header.get(13)?)?..end)?;
    while let [found, high, low, more @ ..] = rest {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let value = more.get(..length)?;
        if *found == kind {
            return Some(value);
        }
        rest = more.get(length..)?;
    }
    None
}

/// How many bytes the addresses and ports of `family` take.
const fn addresses_of(family: u8) -> Option<usize> {
    match family {
        TCP4 => Some(12),
        TCP6 => Some(36),
        _ => None,
    }
}

/// The header at the start of `bytes`: `None` while more bytes are needed to read it, else how many bytes it took and
/// the visitor it names, which is `None` for a connection its sender made for itself.
pub fn read(bytes: &[u8]) -> Result<Option<(usize, Option<SocketAddr>)>, NotAHeader> {
    let start = bytes.get(..bytes.len().min(SIGNATURE.len())).unwrap_or_default();
    if SIGNATURE.get(..start.len()) != Some(start) {
        return Err(NotAHeader);
    }
    let Some(fixed) = bytes.get(..FIXED) else { return Ok(None) };
    let fixed: [u8; FIXED] = fixed.try_into().map_err(|_| NotAHeader)?;
    let [.., command, family, high, low] = fixed;
    let length = usize::from(u16::from_be_bytes([high, low]));
    if !matches!(command, PROXY | LOCAL) || length > MOST_AFTER {
        return Err(NotAHeader);
    }
    let Some(after) = bytes.get(FIXED..FIXED + length) else { return Ok(None) };
    let visitor = match (command, family) {
        (LOCAL, _) => None,
        (_, TCP4) => Some(source(after, 4).ok_or(NotAHeader)?),
        (_, TCP6) => Some(source(after, 16).ok_or(NotAHeader)?),
        _ => return Err(NotAHeader),
    };
    Ok(Some((FIXED + length, visitor)))
}

/// The source address and port in the addresses after the fixed part, each address `width` bytes long.
fn source(after: &[u8], width: usize) -> Option<SocketAddr> {
    let address = after.get(..width)?;
    let port: [u8; 2] = after.get(2 * width..2 * width + 2)?.try_into().ok()?;
    let address = match width {
        4 => IpAddr::from(<[u8; 4]>::try_from(address).ok()?),
        _ => IpAddr::from(<[u8; 16]>::try_from(address).ok()?).to_canonical(),
    };
    Some(SocketAddr::new(address, u16::from_be_bytes(port)))
}

fn v6(address: IpAddr) -> Ipv6Addr {
    match address {
        IpAddr::V4(address) => address.to_ipv6_mapped(),
        IpAddr::V6(address) => address,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(address: &str) -> SocketAddr {
        address.parse().unwrap()
    }

    #[test]
    fn names_the_visitor_it_was_written_for_over_ipv4_and_ipv6() {
        let written = header(at("198.51.100.7:50000"), at("203.0.113.10:443"));
        assert_eq!(written.len(), 28);
        assert_eq!(read(&written), Ok(Some((28, Some(at("198.51.100.7:50000"))))));
        let written = header(at("[2001:db8::7]:50000"), at("203.0.113.10:443"));
        assert_eq!(written.len(), 52, "an IPv4 destination is written as IPv6 beside an IPv6 visitor");
        assert_eq!(read(&written), Ok(Some((52, Some(at("[2001:db8::7]:50000"))))));
    }

    #[test]
    fn reads_an_ipv4_visitor_written_as_ipv6_as_ipv4() {
        let written = header(at("[::ffff:198.51.100.7]:50000"), at("[2001:db8::10]:443"));
        assert_eq!(read(&written), Ok(Some((52, Some(at("198.51.100.7:50000"))))));
    }

    #[test]
    fn asks_for_more_until_the_whole_header_is_there_and_leaves_what_follows() {
        let mut bytes = header(at("198.51.100.7:50000"), at("203.0.113.10:443"));
        for cut in [1, 12, 15, 16, 27] {
            assert_eq!(read(bytes.get(..cut).unwrap()), Ok(None), "{cut} bytes");
        }
        bytes.extend_from_slice(&[0x16, 0x03, 0x01]);
        assert_eq!(
            read(&bytes),
            Ok(Some((28, Some(at("198.51.100.7:50000"))))),
            "the ClientHello is not its"
        );
    }

    #[test]
    fn skips_a_senders_extensions() {
        let mut bytes = header(at("198.51.100.7:50000"), at("203.0.113.10:443"));
        bytes.splice(14..16, 17_u16.to_be_bytes());
        bytes.extend_from_slice(&[0x04, 0x00, 0x02, b'o', b'k']);
        assert_eq!(read(&bytes), Ok(Some((33, Some(at("198.51.100.7:50000"))))));
    }

    #[test]
    fn carries_an_extension_over_what_it_says_and_finds_it_again() {
        for visitor in ["198.51.100.7:50000", "[2001:db8::7]:50000"] {
            let plain = header(at(visitor), at("203.0.113.10:443"));
            let mut covered = Vec::new();
            let written = with_extension(plain.clone(), 0xE0, |said| {
                covered = said.to_vec();
                b"signed".to_vec()
            });
            assert_eq!(said(&written), said(&plain), "the extension is not part of what it says");
            assert_eq!(covered, said(&plain).unwrap());
            assert_eq!(read(&written), Ok(Some((written.len(), Some(at(visitor))))), "and it still reads");
            assert_eq!(extension(&written, 0xE0), Some(b"signed".as_slice()));
            assert_eq!(extension(&written, 0xE1), None, "another kind");
            assert_eq!(extension(&plain, 0xE0), None, "a header with none");
        }
    }

    #[test]
    fn says_its_command_family_and_both_addresses_and_ports() {
        let written = header(at("198.51.100.7:50000"), at("203.0.113.10:443"));
        let said = said(&written).unwrap();
        assert_eq!(said.len(), 14);
        assert_eq!(said.get(..2), Some([PROXY, TCP4].as_slice()));
        assert_eq!(said.get(2..), written.get(16..));
    }

    #[test]
    fn finds_an_extension_after_others_and_none_past_the_headers_end() {
        let mut bytes = header(at("198.51.100.7:50000"), at("203.0.113.10:443"));
        bytes.splice(14..16, 22_u16.to_be_bytes());
        bytes.extend_from_slice(&[0x04, 0x00, 0x02, b'o', b'k', 0xE0, 0x00, 0x02, b'h', b'i']);
        assert_eq!(extension(&bytes, 0xE0), Some(b"hi".as_slice()));
        bytes.splice(14..16, 19_u16.to_be_bytes());
        assert_eq!(extension(&bytes, 0xE0), None, "an extension cut by the header's own length");
        bytes.splice(14..16, 17_u16.to_be_bytes());
        assert_eq!(extension(&bytes, 0xE0), None, "one it does not reach");
    }

    #[test]
    fn names_nobody_for_a_connection_its_sender_made_for_itself() {
        let mut bytes = SIGNATURE.to_vec();
        bytes.extend_from_slice(&[LOCAL, 0x00, 0x00, 0x00]);
        assert_eq!(read(&bytes), Ok(Some((16, None))));
    }

    #[test]
    fn refuses_what_is_not_a_header_it_takes() {
        assert_eq!(read(&[0x16, 0x03, 0x01]), Err(NotAHeader), "TLS");
        assert_eq!(
            read(b"\r\n\r\nGET / HTTP/1.1"),
            Err(NotAHeader),
            "a request that starts with blank lines"
        );
        let written = header(at("198.51.100.7:50000"), at("203.0.113.10:443"));
        let with = |at: usize, value: u8| {
            let mut bytes = written.clone();
            *bytes.get_mut(at).unwrap() = value;
            read(&bytes)
        };
        assert_eq!(with(12, 0x11), Err(NotAHeader), "version 1's command byte");
        assert_eq!(with(13, 0x12), Err(NotAHeader), "UDP");
        assert_eq!(with(13, 0x31), Err(NotAHeader), "a Unix socket");
        assert_eq!(with(14, 0x02), Err(NotAHeader), "more after it than any sender needs");
        assert_eq!(with(15, 0x04), Err(NotAHeader), "too short for the addresses it says it holds");
    }
}
