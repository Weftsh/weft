//! A port the routers of a scenario's servers share, each at its own server's address on the loopback, held at all of
//! them from when it is picked until each router listens.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use tokio::net::{TcpListener, TcpSocket};

use crate::world::Weft;

/// The addresses a port is held at: as many as any scenario has servers.
const PLACES: u8 = 4;

/// One port at every address a scenario's servers may have, each held by a socket that does not listen until its
/// server joins. Free at srv_1's address, it may be taken at srv_2's, or be by the time srv_2 joins ("Address already
/// in use"), so a port taken at any of them is passed over, and none is let go of in between. Never one the kernel
/// hands out. Shared, so a scenario that fails the server holds its port as its router stops (`failover.rs`).
#[derive(Debug)]
pub(crate) struct Places(Vec<(IpAddr, TcpSocket)>);

impl Places {
    pub(super) fn held() -> Self {
        let at = |port: u16| -> std::io::Result<Vec<_>> {
            let addresses = (1..=PLACES).map(|n| IpAddr::V4(Ipv4Addr::new(127, 0, 0, n)));
            addresses.map(|ip| Ok((ip, super::down::bound(SocketAddr::new(ip, port))?))).collect()
        };
        let free = (0..200).find_map(|_| at(weft_testkit::free_port()).ok());
        Self(free.expect("no port is free at every address of a scenario's servers"))
    }

    /// Has the place at `address` listen, for the router of the server that joins there.
    pub(super) fn listen(&mut self, address: IpAddr) -> TcpListener {
        let at = self.0.iter().position(|(ip, _)| *ip == address);
        let at = at.unwrap_or_else(|| panic!("no place is held for a server's router at {address}"));
        self.0.remove(at).1.listen(1024).unwrap()
    }
}

/// A listener at `address` for a router's HTTPS and channel, on the one port the scenario's routers share, as on
/// servers.
pub(super) fn channel_at(world: &mut Weft, address: IpAddr) -> TcpListener {
    world.channel.get_or_insert_with(Places::held).listen(address)
}

#[cfg(test)]
#[path = "places_tests.rs"]
mod tests;
