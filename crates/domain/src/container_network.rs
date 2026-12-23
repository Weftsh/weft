//! The network of its own whatever runs a customer's code has: an app's container, a build's (decision 0166), and a
//! Dockerfile's build, `buildah` itself with it (decision 0220). pasta joins it to the server's. This is what it is made
//! of, as text, so that everything that makes one makes the same: its addresses, what it may never reach and why, what it
//! may reach on the server's loopback, and how it resolves names.

use core::net::{IpAddr, Ipv4Addr};

use crate::APP_PORTS;

/// Where a container's DNS queries go, and its gateway: pasta answers there with the server's own resolver.
pub const DNS: &str = "169.254.1.1";

/// A container's own addresses in its network: link-local and a unique local one, which no server has.
pub const ADDRESSES: [&str; 2] = ["169.254.1.2", "fd77:6566:7400::2"];

/// The size of the IPv4 network those are in, which `DNS` is in too.
pub const NETMASK: &str = "16";

/// What of the link-local range is the network's own, `DNS` and the container among it: its first address and prefix.
const OWN: (Ipv4Addr, u32) = (Ipv4Addr::new(169, 254, 1, 0), 30);

/// Addresses no container may reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused {
    /// Whose they are.
    pub whose: &'static str,
    /// In CIDR notation, a single address with its whole length.
    pub addresses: &'static [&'static str],
    /// What answers there that no app or build may ask.
    pub why: &'static str,
}

/// Every link-local IPv4 address, refused but for the network's own ([`OWN`]).
const LINK_LOCAL: &str = "169.254.0.0/16";

/// What a container may never reach, whichever cloud its server is in: where each cloud tells a server who it is and
/// what it may do. The server's own programs still reach them, pasta's DNS among them (it asks the server's resolver
/// from outside the network, which on Azure is one of these).
///
/// The addresses are those cloud-init asks as a server first boots (its `sources`, release 26.2), with AWS's others
/// beside its metadata service, Google's IPv6 one, and Azure's `168.63.129.16`, from Microsoft's "What is IP address
/// 168.63.129.16?". An address added here is refused by every network made from then on, and by those of apps that
/// run already as the next agent takes them over.
pub const REFUSED: [Refused; 9] = [
    Refused {
        whose: "every cloud",
        addresses: &[LINK_LOCAL],
        why: "the metadata service (169.254.169.254; Scaleway's at 169.254.42.42): what a server Weft made was given \
              at its first boot, its agent's key among it, and what a server someone brought may do in its cloud; \
              beside it AWS's DNS, time and containers' credentials",
    },
    Refused {
        whose: "Alibaba Cloud",
        addresses: &["100.100.100.200/32"],
        why: "its metadata service, with the credentials of the server's RAM role",
    },
    Refused {
        whose: "Azure",
        addresses: &["168.63.129.16/32"],
        why: "its WireServer: the goal state of the server's agent, with the certificates that open its extensions' \
              protected settings",
    },
    Refused {
        whose: "AWS",
        addresses: &["fd00:ec2::/32"],
        why: "its metadata service (fd00:ec2::254), with the credentials of the server's role, and its DNS, time and \
              containers' credentials beside it",
    },
    Refused {
        whose: "Google Cloud",
        addresses: &["fd20:ce::254/128"],
        why: "its metadata service, with the token of the server's service account",
    },
    Refused {
        whose: "Oracle Cloud",
        addresses: &["fd00:c1::a9fe:a9fe/128"],
        why: "its metadata service, with the certificates of the server's principal",
    },
    Refused {
        whose: "Akamai (Linode)",
        addresses: &["fd00:a9fe:a9fe::1/128"],
        why: "its metadata service, with the server's user data",
    },
    Refused {
        whose: "Scaleway",
        addresses: &["fd00:42::42/128"],
        why: "its metadata service, with the server's user data",
    },
    Refused {
        whose: "Hetzner and every OpenStack cloud (OVHcloud among them)",
        addresses: &["fe80::a9fe:a9fe/128"],
        why: "their metadata service, with the server's user data",
    },
];

/// The routes that refuse [`REFUSED`], IPv4's and IPv6's apart, as `ip route` names them. The network's own addresses
/// are left out of the link-local range by naming what is around them, each range narrower than the network's own
/// ([`NETMASK`]), so that it wins over it and leaves it in place.
#[must_use]
pub fn refused_routes() -> (Vec<String>, Vec<String>) {
    let (mut four, mut six) = (Vec::new(), Vec::new());
    for address in REFUSED.iter().flat_map(|refused| refused.addresses) {
        match *address {
            LINK_LOCAL => four.extend(around_its_own()),
            six_address if six_address.contains(':') => six.push(six_address.to_owned()),
            four_address => four.push(four_address.to_owned()),
        }
    }
    (four, six)
}

/// The link-local range but for [`OWN`]: at each size between the two, the half the network's own addresses are not in.
fn around_its_own() -> impl Iterator<Item = String> {
    let (own, narrowest) = OWN;
    (17..=narrowest).map(move |prefix| {
        let half = 1_u32 << (32 - prefix);
        let beside = (u32::from(own) & !(half - 1)) ^ half;
        format!("{}/{prefix}", Ipv4Addr::from(beside))
    })
}

/// The nftables table in a container's network that refuses [`REFUSED`].
pub const REFUSED_TABLE: &str = "weft_refused";

/// The script that refuses, in the network it runs in, what a container may never reach ([`REFUSED`]), twice over. A
/// firewall drops whatever is sent there, however its sender chose its way: a socket tied to an interface
/// (`SO_BINDTODEVICE`, which no capability guards) is not held to the routes. Then routes prohibit it, so that whoever
/// only asks is told at once and does not wait. Run in a network that refuses them already, it leaves it as it is, with
/// no moment between: the table is replaced in one step, each route too. IPv6's routes only where the kernel has it.
/// Run as root of the namespaces pasta made, which a container (no capabilities) cannot take any of it from.
#[must_use]
pub fn refusing() -> String {
    let (four, six) = refused_routes();
    let table = format!("table inet {REFUSED_TABLE}");
    let dropped = |kind: &str, ranges: &[String]| format!("{kind} daddr {{ {} }} drop", ranges.join(", "));
    format!(
        "printf '%s\\n' '{table}' 'delete {table}' '{table} {{ chain output {{' \
         'type filter hook output priority filter; policy accept' '{}' '{}' '}}' '}}' | nft -f - && \
         printf 'route replace prohibit %s\\n' {} | ip -batch - && {{ ! [ -e /proc/net/if_inet6 ] || \
         printf 'route replace prohibit %s\\n' {} | ip -6 -batch -; }}",
        dropped("ip", &four),
        dropped("ip6", &six),
        four.join(" "),
        six.join(" ")
    )
}

/// What pasta is told of the network's addresses. `ipv6`: whether the kernel has it. Where it does not, a pasta from
/// 2025 on that is given an IPv6 address makes no network at all ("Couldn't set IPv6 address(es) in namespace").
#[must_use]
pub fn addressing(ipv6: bool) -> Vec<&'static str> {
    let [four, six] = ADDRESSES;
    let mut args = vec!["--no-map-gw", "--dns-forward", DNS];
    args.extend(["--address", four, "--netmask", NETMASK, "--gateway", DNS]);
    if ipv6 {
        args.extend(["--address", six]);
    } else {
        args.push("--ipv4-only");
    }
    args
}

/// What a container's `/etc/resolv.conf` says, from the server's: its queries go to `DNS`, where pasta answers with
/// the server's resolver, which a container cannot reach (`127.0.0.53`, systemd-resolved's, is the server's loopback);
/// the server's search domains and options stay.
#[must_use]
pub fn resolver(server: &str) -> String {
    let kept = server.lines().filter(|line| {
        let word = line.split_whitespace().next().unwrap_or_default();
        matches!(word, "search" | "domain" | "options")
    });
    let mut text = format!("nameserver {DNS}\n");
    for line in kept {
        text.push_str(line.trim());
        text.push('\n');
    }
    text
}

/// The settings that name a proxy the agent passes on: one on the server's loopback is reached through the
/// container's own.
pub const PROXIES: [&str; 4] = ["HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy"];

/// The ports on the server's loopback a container may reach: the proxies `passed` names there, then `reach`; never
/// a port an app may be given.
#[must_use]
pub fn outward(passed: &[(String, String)], reach: &[u16]) -> Vec<u16> {
    let proxies = passed
        .iter()
        .filter(|(name, _)| PROXIES.contains(&name.as_str()))
        .filter_map(|(_, url)| on_loopback(url));
    let (low, high) = APP_PORTS;
    let mut ports: Vec<u16> = proxies
        .chain(reach.iter().copied())
        .filter(|port| *port != 0 && !(low..=high).contains(port))
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// The port of a proxy's URL whose host is the server's loopback: the one it names, or its scheme's (`http` when it
/// names none); nothing for a proxy anywhere else.
fn on_loopback(url: &str) -> Option<u16> {
    let (scheme, rest) = url.trim().split_once("://").map_or(("http", url.trim()), |(s, r)| (s, r));
    let authority = rest.split(['/', '?', '#']).next()?;
    let address = authority.rsplit_once('@').map_or(authority, |(_, address)| address);
    let (host, port) = match address.strip_prefix('[') {
        Some(v6) => {
            let (host, after) = v6.split_once(']')?;
            (host, after.strip_prefix(':'))
        }
        None => address.rsplit_once(':').map_or((address, None), |(host, port)| (host, Some(port))),
    };
    let loopback =
        host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if !loopback {
        return None;
    }
    match port {
        Some(port) => port.parse().ok(),
        None if scheme.eq_ignore_ascii_case("https") => Some(443),
        None => Some(80),
    }
}

#[cfg(test)]
#[path = "container_network_tests.rs"]
mod tests;
