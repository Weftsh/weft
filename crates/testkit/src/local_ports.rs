//! Ports for a test's own listeners. Each comes from Weft's range for apps (20000–29999), below the kernel's ephemeral
//! range (32768–60999 by default), as the agent picks an app's (`bins/agent/src/app_ports.rs`). A port the kernel
//! handed out for `bind(0)` and was given back is the kernel's again: in a busy run another test's `bind(0)` takes it
//! before the listener it was meant for binds it, and may hold it for minutes (and two such ports, one asked for after
//! the other was given back, can be the same).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::net::{Ipv4Addr, TcpListener};

/// Where the ports come from: Weft's range for apps, which no Linux default hands out for `bind(0)` or a connection.
const RANGE: (u16, u16) = (20_000, 29_999);

/// How many ports are tried before a test is failed for finding none.
const TRIES: u64 = 1_000;

/// A port of Weft's range that nothing on the loopback listens on now, chosen at random.
pub fn free_port() -> u16 {
    let [port] = free_ports();
    port
}

/// `N` different ports of Weft's range that nothing on the loopback listens on now, chosen at random. Each found is
/// held until all are, so no two are the same.
pub fn free_ports<const N: usize>() -> [u16; N] {
    let (low, high) = RANGE;
    let random = RandomState::new();
    let mut held: Vec<TcpListener> = Vec::with_capacity(N);
    for attempt in 0..TRIES {
        if held.len() == N {
            break;
        }
        let port = low + u16::try_from(random.hash_one(attempt) % u64::from(high - low + 1)).unwrap();
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            held.push(listener);
        }
    }
    assert_eq!(held.len(), N, "no {N} free ports in {low}–{high} after {TRIES} tries");
    std::array::from_fn(|n| held[n].local_addr().unwrap().port())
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
}
