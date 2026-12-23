//! Ports for a test's own listeners, and one where nobody listens. Each comes from Weft's range for apps
//! (20000–29999), below the kernel's ephemeral range (32768–60999 by default), as the agent picks an app's
//! (`bins/agent/src/app_ports.rs`). A port the kernel handed out for `bind(0)` and was given back is the kernel's
//! again: in a busy run another test's `bind(0)` takes it before the listener it was meant for binds it, and may hold
//! it for minutes (and two such ports, one asked for after the other was given back, can be the same).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener};
use std::os::fd::OwnedFd;

use rustix::io::{FdFlags, fcntl_setfd};
use rustix::net::{AddressFamily, SocketType};

/// Where the ports come from: Weft's range for apps, which no Linux default hands out for `bind(0)` or a connection.
const RANGE: (u16, u16) = (20_000, 29_999);

/// How many ports are tried before a test is failed for finding none.
const TRIES: u64 = 1_000;

/// A test's own listener on the loopback, on a port of Weft's range chosen at random and held from when it is picked.
pub fn listener() -> TcpListener {
    let [listener] = listeners([Ipv4Addr::LOCALHOST.into()]);
    listener
}

/// A test's own listeners on one port of Weft's range, chosen at random, one at each of `addresses` and held there
/// from when it is picked. A port taken at any of them is passed over.
pub fn listeners<const N: usize>(addresses: [IpAddr; N]) -> [TcpListener; N] {
    held_at(at_random(), addresses)
}

fn held_at<const N: usize>(mut ports: impl Iterator<Item = u16>, addresses: [IpAddr; N]) -> [TcpListener; N] {
    let at =
        |port| addresses.iter().map(|ip| TcpListener::bind((*ip, port)).ok()).collect::<Option<Vec<_>>>();
    let held = ports.find_map(at).unwrap_or_else(|| panic!("no port is free at each of {addresses:?}"));
    held.try_into().unwrap()
}

/// A port of Weft's range that nothing on the loopback listens on now, chosen at random, for another program to bind.
/// It is let go of at once, so another test may take it first: a test that hands it on tries again with another port
/// when that happened. A test that listens itself takes a `listener`, which nobody can take from it.
pub fn free_port() -> u16 {
    let [port] = free_ports();
    port
}

/// `N` different ports, each as `free_port` gives one. Each found is held until all are, so no two are the same.
pub fn free_ports<const N: usize>() -> [u16; N] {
    let mut held: Vec<TcpListener> = Vec::with_capacity(N);
    for port in at_random() {
        if held.len() == N {
            break;
        }
        held.extend(TcpListener::bind((Ipv4Addr::LOCALHOST, port)));
    }
    assert_eq!(held.len(), N, "no {N} free ports in {RANGE:?} after {TRIES} tries");
    std::array::from_fn(|n| held[n].local_addr().unwrap().port())
}

/// An address on the loopback that refuses every connection, and that nobody else can listen on, for as long as this is
/// kept. A port let go of refuses too, but only until another test listens there.
#[derive(Debug)]
pub struct ClosedPort {
    address: SocketAddr,
    _held: OwnedFd,
}

impl ClosedPort {
    /// The address that refuses.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

/// Holds a port of Weft's range, chosen at random, by a socket that is bound to it and does not listen.
pub fn closed_port() -> ClosedPort {
    let hold = |port| {
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        // Never with `SO_REUSEADDR`: every listener the standard library binds sets it, and Linux lets two sockets that
        // both do share a port while neither listens.
        let held = rustix::net::socket(AddressFamily::INET, SocketType::STREAM, None).unwrap();
        // On its own, as macOS has no flag for it at `socket`: a child started in between only holds the port longer.
        fcntl_setfd(&held, FdFlags::CLOEXEC).unwrap();
        rustix::net::bind(&held, &at).ok()?;
        Some(ClosedPort { address: at.into(), _held: held })
    };
    at_random().find_map(hold).unwrap_or_else(|| panic!("no port in {RANGE:?} is free after {TRIES} tries"))
}

/// The ports a test tries: of Weft's range, at random.
fn at_random() -> impl Iterator<Item = u16> {
    let (low, high) = RANGE;
    let random = RandomState::new();
    (0..TRIES).map(move |attempt| {
        low + u16::try_from(random.hash_one(attempt) % u64::from(high - low + 1)).unwrap()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_different_ports_below_the_kernels_ephemeral_range_that_can_be_listened_on() {
        let ports: [u16; 8] = free_ports();
        let mut distinct = ports.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), ports.len(), "{ports:?}");
        let range = std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range").unwrap();
        let ephemeral: u16 = range.split_whitespace().next().unwrap().parse().unwrap();
        for port in ports {
            assert!((RANGE.0..=RANGE.1).contains(&port) && port < ephemeral, "{port}");
            drop(TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());
        }
    }
    const PLACES: [IpAddr; 2] = [IpAddr::V4(Ipv4Addr::LOCALHOST), IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2))];

    #[test]
    fn a_listeners_port_is_refused_to_everyone_else_at_each_address_from_when_it_is_picked() {
        let held = listeners(PLACES);
        let port = held[0].local_addr().unwrap().port();
        assert!((RANGE.0..=RANGE.1).contains(&port), "{port}");
        for (listener, address) in held.iter().zip(PLACES) {
            assert_eq!(listener.local_addr().unwrap(), (address, port).into());
            let taken = TcpListener::bind((address, port)).unwrap_err();
            assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse, "{address}");
        }
        let alone = listener().local_addr().unwrap();
        assert_eq!(alone.ip(), PLACES[0]);
    }

    #[test]
    fn a_closed_port_refuses_every_connection_and_everyone_who_would_listen_there() {
        let closed = closed_port();
        for _ in 0..3 {
            let asked = std::net::TcpStream::connect(closed.address()).unwrap_err();
            assert_eq!(asked.kind(), std::io::ErrorKind::ConnectionRefused);
            let taken = TcpListener::bind(closed.address()).unwrap_err();
            assert_eq!(taken.kind(), std::io::ErrorKind::AddrInUse);
        }
    }

    /// Free at the first address, a port may be taken at the second, where a router's test once bound it unasked.
    #[test]
    fn passes_over_a_port_that_is_taken_at_any_of_the_addresses() {
        let taken = held_at(at_random(), [PLACES[1]]);
        let port = taken[0].local_addr().unwrap().port();
        let held = held_at(std::iter::once(port).chain(at_random()), PLACES);
        assert_ne!(held[0].local_addr().unwrap().port(), port);
    }
}
