//! Where this server is reached, when nobody said (decision 0050): the address its route to the control plane
//! leaves from. On a server with its public address on its own interface (DigitalOcean, Hetzner, Vultr and
//! most others) that is the public address; behind NAT it is a private one, which DNS leaves out, and the
//! operator sets `WEFT_PUBLIC_ADDRESS`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs, UdpSocket};

/// The local address of the route to `control_plane` (a URL), found by connecting a UDP socket, which sends
/// nothing. `None` when the name does not resolve or no route leaves.
pub(crate) fn towards(control_plane: &str) -> Option<IpAddr> {
    let rest = control_plane.split_once("://").map_or(control_plane, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let https = control_plane.starts_with("https://");
    let with_port = if has_port(authority) {
        authority.to_owned()
    } else {
        format!("{authority}:{}", if https { 443 } else { 80 })
    };
    let target = with_port.to_socket_addrs().ok()?.next()?;
    let any: SocketAddr = match target {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(any).ok()?;
    socket.connect(target).ok()?;
    Some(socket.local_addr().ok()?.ip()).filter(|ip| !ip.is_unspecified())
}

/// Whether `authority` names a port: `host:80`, `[::1]:80`, not `[::1]`.
fn has_port(authority: &str) -> bool {
    match authority.rsplit_once(':') {
        Some((host, port)) => {
            !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) && !host.ends_with('[')
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_address_its_route_to_the_control_plane_leaves_from() {
        assert_eq!(towards("http://127.0.0.1:4700"), Some(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        // `localhost` is 127.0.0.1 here and ::1 first on GitHub's runners: either way, the loopback it leaves from.
        let localhost = towards("http://localhost:4700/v1");
        assert!(localhost.is_some_and(|ip| ip.is_loopback()), "{localhost:?}");
        // A space in the host fails getaddrinfo everywhere. `.invalid` alone is not enough in this
        // cloud sandbox: its DNS answers every name, so `weft.invalid` resolves.
        assert_eq!(towards("http://weft host.invalid"), None, "a name that does not resolve");
    }

    #[test]
    fn reads_the_port_from_the_authority() {
        assert!(has_port("cp:4700") && has_port("[::1]:80"));
        assert!(!has_port("cp") && !has_port("[::1]"));
    }
}
