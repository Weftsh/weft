//! The host a request asks for, as its `Host` header writes it: read once, by one rule, so what decides which app
//! answers and what that app is told are the same name. A router that took the name up to the first `:` and handed
//! the app the rest as it came would let `shop.com:x@evil.com` open shop's app and be put in the links it writes.

use core::net::Ipv6Addr;
use std::fmt;

/// A name (or an address) and the port the browser asked it on, if it wrote one. Written back, it is its own
/// canonical form: the name in lower case, the port in digits.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestHost {
    name: String,
    port: Option<u16>,
}

impl RequestHost {
    /// `written` as `<name>` or `<name>:<port>` (RFC 9110, section 7.2): a name of letters, digits, `-`, `_` and `.`,
    /// or an IPv6 address in brackets. Anything else names no host: none.
    pub fn parse(written: &str) -> Option<Self> {
        let (name, port) = if written.starts_with('[') {
            let end = written.find(']')? + 1;
            let (name, port) = written.split_at_checked(end)?;
            name.strip_prefix('[')?.strip_suffix(']')?.parse::<Ipv6Addr>().ok()?;
            (name, if port.is_empty() { None } else { Some(port.strip_prefix(':')?) })
        } else {
            let (name, port) =
                written.split_once(':').map_or((written, None), |(name, port)| (name, Some(port)));
            let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
            if name.is_empty() || !name.bytes().all(plain) {
                return None;
            }
            (name, port)
        };
        // A port left empty is the scheme's own, as RFC 3986 reads it.
        let port = match port.filter(|port| !port.is_empty()) {
            None => None,
            Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => {
                Some(port.parse().ok().filter(|port| *port != 0)?)
            }
            Some(_) => return None,
        };
        Some(Self { name: name.to_ascii_lowercase(), port })
    }

    /// The name alone, in lower case: what routes are looked up by.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The port, where the browser wrote one.
    pub const fn port(&self) -> Option<u16> {
        self.port
    }
}

impl fmt::Display for RequestHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)?;
        self.port.map_or(Ok(()), |port| write!(f, ":{port}"))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(written: &str) -> Option<(String, Option<u16>)> {
        RequestHost::parse(written).map(|host| (host.name().to_owned(), host.port()))
    }

    #[test]
    fn reads_a_name_or_an_address_with_or_without_a_port() {
        let host = |name: &str, port| Some((name.to_owned(), port));
        assert_eq!(read("shop.weft.app"), host("shop.weft.app", None));
        assert_eq!(read("Shop.Weft.App:8443"), host("shop.weft.app", Some(8443)));
        assert_eq!(read("shop.weft.app:"), host("shop.weft.app", None));
        assert_eq!(read("my_app--x.weft.app."), host("my_app--x.weft.app.", None));
        assert_eq!(read("127.0.0.1:4700"), host("127.0.0.1", Some(4700)));
        assert_eq!(read("[::1]"), host("[::1]", None));
        assert_eq!(read("[2001:DB8::1]:80"), host("[2001:db8::1]", Some(80)));
    }

    #[test]
    fn refuses_what_says_more_than_a_host_and_a_port() {
        for written in [
            "",
            ":80",
            "shop.com:x",
            "shop.com:80:80",
            "shop.com:+80",
            "shop.com: 80",
            "shop.com:0",
            "shop.com:65536",
            "shop.com:x@evil.com",
            "shop.com:80@evil.com",
            "user@shop.com",
            "shop.com/evil",
            "shop.com?x",
            "shop.com#x",
            "shop.com\\evil",
            "shop.com evil.com",
            "shop.com, evil.com",
            "shöp.com",
            "::1",
            "[::1",
            "[::1]x",
            "[::1]:x",
            "[shop.com]",
            "[]",
            "[fe80::1%25eth0]",
        ] {
            assert_eq!(read(written), None, "{written:?}");
        }
    }

    proptest! {
        /// Whatever a visitor writes, what is read says one host, and says it again when it is written back.
        #[test]
        fn what_is_read_is_read_the_same_again(written in "\\PC{0,40}|[a-zA-Z0-9.:@\\[\\]_-]{0,24}") {
            if let Some(host) = RequestHost::parse(&written) {
                let said = host.to_string();
                prop_assert_eq!(RequestHost::parse(&said), Some(host.clone()));
                prop_assert!(written.to_ascii_lowercase().starts_with(host.name()));
                prop_assert!(!said.contains(['@', '/', '?', '#', '\\', ' ', ',']));
            }
        }
    }
}
