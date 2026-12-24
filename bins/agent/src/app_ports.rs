//! Ports for apps' web processes. They come from Weft's own range (`APP_PORTS`, 20000–29999), which the install
//! closes to everyone but the server itself (decision 0076), and never from the range the kernel hands out for
//! `bind(0)` and for outbound connections (its ephemeral range, 32768–60999 by default) on a server that moved it
//! there, where any process could take one between the agent choosing it and the app listening on it. Ports are
//! chosen at random, so agents sharing a machine
//! (as the scenarios' do) rarely choose the same one; never one this agent's apps already use, and only one that
//! is free when chosen. Rarely is not never: an app counts as serving only on a socket of its own (`listener`),
//! and goes on another port when a program took its own first.
//!
//! The check itself never listens. It did once, and a program another thread was starting held a copy of its socket
//! until it ran: the agent, asking whether the app it had just started listened, was answered by its own check.

use std::collections::BTreeSet;
use std::hash::BuildHasher;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::os::fd::OwnedFd;

use rustix::net::{AddressFamily, SocketFlags, SocketType, sockopt};
use weft_domain::APP_PORTS;
/// How many ports to try before giving up.
const TRIES: u64 = 200;

/// A port for a web process: in `APP_PORTS`, free now, outside the kernel's ephemeral range, and not in `taken`.
pub(crate) fn pick(taken: &BTreeSet<u16>) -> Result<u16, String> {
    let ranges = outside(APP_PORTS, ephemeral());
    let total: u64 = ranges.iter().map(|(low, high)| u64::from(high - low) + 1).sum();
    let random = std::collections::hash_map::RandomState::new();
    let candidates = (0..TRIES).filter_map(|attempt| {
        let n = random.hash_one(attempt).checked_rem(total)?;
        nth(&ranges, n)
    });
    pick_from(candidates, taken).ok_or_else(|| {
        let (low, high) = APP_PORTS;
        format!("no free port for the app in {low}–{high}, outside the kernel's ephemeral range")
    })
}

/// The first of `candidates` not in `taken` that nothing listens on.
fn pick_from(candidates: impl IntoIterator<Item = u16>, taken: &BTreeSet<u16>) -> Option<u16> {
    candidates.into_iter().find(|port| !taken.contains(port) && free(*port))
}

/// Whether nothing listens on `port` on the server's loopback now.
pub(crate) fn free(port: u16) -> bool {
    bound(port).is_ok()
}

/// A socket bound to `port` that does not listen, which fails where something does. With `SO_REUSEADDR`, as most
/// servers set it, so an app may listen beside a copy of it that is still open.
fn bound(port: u16) -> rustix::io::Result<OwnedFd> {
    let socket =
        rustix::net::socket_with(AddressFamily::INET, SocketType::STREAM, SocketFlags::CLOEXEC, None)?;
    sockopt::set_socket_reuseaddr(&socket, true)?;
    rustix::net::bind(&socket, &SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))?;
    Ok(socket)
}

/// The kernel's ephemeral range, from `/proc`; Linux's default where it cannot be read.
fn ephemeral() -> (u16, u16) {
    std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range")
        .ok()
        .and_then(|text| {
            let mut bounds = text.split_whitespace().map(str::parse::<u16>);
            Some((bounds.next()?.ok()?, bounds.next()?.ok()?))
        })
        .unwrap_or((32_768, 60_999))
}

/// The ports of `(low, high)` that the range `(start, end)` leaves, as inclusive ranges.
fn outside((low, high): (u16, u16), (start, end): (u16, u16)) -> Vec<(u16, u16)> {
    let mut ranges = Vec::new();
    if start > low {
        ranges.push((low, high.min(start - 1)));
    }
    if end < high {
        ranges.push((low.max(end + 1), high));
    }
    ranges
}

/// The `n`th port of `ranges`, counting from zero.
fn nth(ranges: &[(u16, u16)], mut n: u64) -> Option<u16> {
    for (low, high) in ranges {
        let size = u64::from(high - low) + 1;
        if n < size {
            return u16::try_from(u64::from(*low) + n).ok();
        }
        n -= size;
    }
    None
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn never_picks_a_port_the_kernel_could_hand_to_another_process() {
        let (start, end) = ephemeral();
        for _ in 0..200 {
            let port = pick(&BTreeSet::new()).unwrap();
            assert!((APP_PORTS.0..=APP_PORTS.1).contains(&port), "{port} is not one the install closes");
            assert!(!(start..=end).contains(&port), "{port} is in the ephemeral range {start}–{end}");
        }
    }

    #[test]
    fn never_picks_a_port_its_apps_use_or_something_listens_on() {
        let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let busy = listening.local_addr().unwrap().port();
        let used_by_an_app = 20_000;
        let taken = BTreeSet::from([used_by_an_app]);
        // None is picked where another test listens on the free one first: then again with another.
        let (picked, free) = std::iter::repeat_with(weft_testkit::free_port)
            .filter(|free| *free != used_by_an_app)
            .take(5)
            .find_map(|free| Some((pick_from([used_by_an_app, busy, free], &taken)?, free)))
            .expect("the free port is never picked");
        assert_eq!(picked, free);
        assert_eq!(pick_from([busy], &taken), None);
    }

    /// A program another thread starts holds a copy of the check's socket until it runs: nothing may be answered there
    /// meanwhile, and the app must still be able to listen.
    #[test]
    fn checks_a_port_without_answering_on_it_or_keeping_the_app_from_it() {
        let port = pick(&BTreeSet::new()).unwrap();
        let checking = bound(port).unwrap();
        let asked = std::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port));
        assert_eq!(asked.unwrap_err().kind(), std::io::ErrorKind::ConnectionRefused);
        let app = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
        assert!(!free(port), "an app listens on it");
        drop((checking, app));
    }

    #[test]
    fn leaves_out_the_ephemeral_range_wherever_it_is() {
        assert_eq!(outside(APP_PORTS, (32_768, 60_999)), [(20_000, 29_999)]);
        assert_eq!(outside(APP_PORTS, (1_024, 65_535)), []);
        assert_eq!(outside(APP_PORTS, (25_000, 60_999)), [(20_000, 24_999)]);
        assert_eq!(outside(APP_PORTS, (1_024, 21_999)), [(22_000, 29_999)]);
        assert_eq!(outside(APP_PORTS, (22_000, 22_999)), [(20_000, 21_999), (23_000, 29_999)]);
        assert_eq!(nth(&outside(APP_PORTS, (22_000, 22_999)), 2_000), Some(23_000));
        assert_eq!(nth(&[(10_000, 10_001)], 2), None);
    }
}
