//! The PROXY protocol's second version (decision 0086), HAProxy's binary header: what an edge server's router writes
//! before the bytes of a connection it passes on, naming the visitor, and what the router it reaches reads before the
//! TLS that follows. Only TCP over IPv4 or IPv6 is written or believed; a header's extensions are skipped.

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
pub(crate) struct NotAHeader;

/// The header naming `visitor` as the connection's source and `local`, the address the visitor reached, as where it
/// was going. Both are written as IPv6 when either is.
pub(crate) fn header(visitor: SocketAddr, local: SocketAddr) -> Vec<u8> {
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

/// The header at the start of `bytes`: `None` while more bytes are needed to read it, else how many bytes it took and
/// the visitor it names, which is `None` for a connection its sender made for itself.
pub(crate) fn read(bytes: &[u8]) -> Result<Option<(usize, Option<SocketAddr>)>, NotAHeader> {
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
