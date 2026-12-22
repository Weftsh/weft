//! An address or a range of them, as a firewall rule names it (decision 0056): `203.0.113.7`, `198.51.100.0/24`,
//! `2001:db8::/32`.

// `core::net` holds addresses alone, no sockets: the domain does no I/O with it.
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::fmt;
use std::str::FromStr;

/// A network: an address with its prefix length, kept with every host bit cleared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IpNet {
    network: IpAddr,
    prefix: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IpNetError {
    #[error("`{0}` is not an IP address or a range like 198.51.100.0/24")]
    Shape(String),
    #[error("`{0}` has a prefix longer than its address: at most /32 for IPv4 and /128 for IPv6")]
    Prefix(String),
}

impl IpNet {
    /// Every address there is, IPv4 and IPv6.
    pub const EVERY: [Self; 2] = [
        Self { network: IpAddr::V4(Ipv4Addr::UNSPECIFIED), prefix: 0 },
        Self { network: IpAddr::V6(Ipv6Addr::UNSPECIFIED), prefix: 0 },
    ];

    /// One address alone: `/32` or `/128`. An IPv4 address written as IPv6 is IPv4.
    pub fn host(ip: IpAddr) -> Self {
        let ip = canonical(ip);
        Self { network: ip, prefix: width(ip) }
    }

    /// `ip/prefix`, its host bits cleared.
    pub fn new(ip: IpAddr, prefix: u8) -> Result<Self, IpNetError> {
        let ip = canonical(ip);
        if prefix > width(ip) {
            return Err(IpNetError::Prefix(format!("{ip}/{prefix}")));
        }
        Ok(Self { network: masked(ip, prefix), prefix })
    }

    /// Reads `203.0.113.7`, `198.51.100.0/24` or `2001:db8::/32`. A range written with host bits set
    /// (`198.51.100.7/24`) is read as its network; `written_as_network` says whether it was.
    pub fn parse(text: &str) -> Result<Self, IpNetError> {
        let text = text.trim();
        let shape = || IpNetError::Shape(text.to_owned());
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => {
                if prefix.is_empty() || prefix.len() > 3 || !prefix.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(shape());
                }
                (address, Some(prefix.parse::<u8>().map_err(|_| shape())?))
            }
            None => (text, None),
        };
        let ip = IpAddr::from_str(address).map_err(|_| shape())?;
        match prefix {
            Some(prefix) => Self::new(ip, prefix),
            None => Ok(Self::host(ip)),
        }
    }

    /// Whether `text` named this network exactly, host bits clear: false for `198.51.100.7/24`.
    pub fn written_as_network(&self, text: &str) -> bool {
        let text = text.trim();
        match text.split_once('/') {
            Some((address, _)) => IpAddr::from_str(address).is_ok_and(|ip| canonical(ip) == self.network),
            None => true,
        }
    }

    pub const fn network(&self) -> IpAddr {
        self.network
    }

    pub const fn prefix(&self) -> u8 {
        self.prefix
    }

    /// Whether `ip` is in this network. An IPv4 address written as IPv6 is judged as IPv4.
    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        width(ip) == width(self.network) && masked(ip, self.prefix) == self.network
    }
}

impl fmt::Display for IpNet {
    /// One address alone as itself, a range as `network/prefix`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.prefix == width(self.network) {
            write!(f, "{}", self.network)
        } else {
            write!(f, "{}/{}", self.network, self.prefix)
        }
    }
}

/// An IPv4 address seen on a dual-stack socket (`::ffff:203.0.113.7`) as the IPv4 address it is.
pub fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// What a rate limit counts by (decision 0056): an IPv4 address itself, an IPv6 address by its /64, which is
/// what one host is usually given.
pub fn rate_key(ip: IpAddr) -> IpAddr {
    match canonical(ip) {
        IpAddr::V6(v6) => masked(IpAddr::V6(v6), 64),
        v4 => v4,
    }
}

const fn width(ip: IpAddr) -> u8 {
    match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    }
}

fn masked(ip: IpAddr, prefix: u8) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => {
            let mask = u32::MAX.checked_shl(32 - u32::from(prefix)).unwrap_or(0);
            IpAddr::V4(Ipv4Addr::from(u32::from(v4) & mask))
        }
        IpAddr::V6(v6) => {
            let mask = u128::MAX.checked_shl(128 - u32::from(prefix)).unwrap_or(0);
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & mask))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn reads_an_address_alone_and_a_range() {
        assert_eq!(IpNet::parse("203.0.113.7").unwrap().to_string(), "203.0.113.7");
        assert_eq!(IpNet::parse(" 198.51.100.0/24 ").unwrap().to_string(), "198.51.100.0/24");
        assert_eq!(IpNet::parse("2001:db8::/32").unwrap().to_string(), "2001:db8::/32");
        assert_eq!(IpNet::parse("2001:db8::1").unwrap().to_string(), "2001:db8::1");
        assert_eq!(IpNet::parse("0.0.0.0/0").unwrap().to_string(), "0.0.0.0/0");
    }

    #[test]
    fn keeps_a_range_written_with_host_bits_as_its_network_and_says_so() {
        let net = IpNet::parse("198.51.100.7/24").unwrap();
        assert_eq!(net.to_string(), "198.51.100.0/24");
        assert!(!net.written_as_network("198.51.100.7/24"));
        assert!(IpNet::parse("198.51.100.0/24").unwrap().written_as_network("198.51.100.0/24"));
    }

    #[test]
    fn refuses_what_is_not_an_address_or_a_range() {
        for text in
            ["", "shop", "203.0.113", "203.0.113.7/", "203.0.113.7/x", "203.0.113.7/-1", "1.2.3.4/24/1"]
        {
            assert!(matches!(IpNet::parse(text), Err(IpNetError::Shape(_))), "{text}");
        }
        assert!(matches!(IpNet::parse("203.0.113.7/33"), Err(IpNetError::Prefix(_))));
        assert!(matches!(IpNet::parse("2001:db8::/129"), Err(IpNetError::Prefix(_))));
    }

    #[test]
    fn contains_the_addresses_of_its_range_and_no_others() {
        let net = IpNet::parse("198.51.100.0/24").unwrap();
        assert!(net.contains(ip("198.51.100.0")) && net.contains(ip("198.51.100.255")));
        assert!(!net.contains(ip("198.51.101.0")));
        assert!(!net.contains(ip("::ffff:198.51.101.1")));
        assert!(!IpNet::parse("2001:db8::/32").unwrap().contains(ip("198.51.100.1")), "another family");
        assert!(IpNet::parse("0.0.0.0/0").unwrap().contains(ip("203.0.113.7")));
    }

    #[test]
    fn judges_an_ipv4_address_seen_on_a_dual_stack_socket_as_ipv4() {
        let net = IpNet::parse("203.0.113.0/24").unwrap();
        assert!(net.contains(ip("::ffff:203.0.113.7")));
        assert_eq!(IpNet::parse("::ffff:203.0.113.7").unwrap().to_string(), "203.0.113.7");
    }

    #[test]
    fn counts_ipv6_by_its_64_and_ipv4_by_itself() {
        assert_eq!(rate_key(ip("2001:db8:1:2:aaaa::1")), ip("2001:db8:1:2::"));
        assert_eq!(rate_key(ip("203.0.113.7")), ip("203.0.113.7"));
        assert_eq!(rate_key(ip("::ffff:203.0.113.7")), ip("203.0.113.7"));
    }

    proptest! {
        #[test]
        fn a_range_reads_back_as_itself_and_holds_its_own_address(bits: u32, prefix in 0u8..=32) {
            let net = IpNet::new(IpAddr::V4(Ipv4Addr::from(bits)), prefix).unwrap();
            prop_assert_eq!(IpNet::parse(&net.to_string()).unwrap(), net);
            prop_assert!(net.contains(IpAddr::V4(Ipv4Addr::from(bits))));
        }

        #[test]
        fn an_ipv6_range_holds_its_own_address(bits: u128, prefix in 0u8..=128) {
            prop_assume!(Ipv6Addr::from(bits).to_ipv4_mapped().is_none());
            let address = IpAddr::V6(Ipv6Addr::from(bits));
            let net = IpNet::new(address, prefix).unwrap();
            prop_assert!(net.contains(address));
            prop_assert_eq!(IpNet::parse(&net.to_string()).unwrap(), net);
        }
    }
}
