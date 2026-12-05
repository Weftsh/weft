//! Ports for apps' web processes. They come from outside the range the kernel hands out for `bind(0)` and for
//! outbound connections (its ephemeral range, 32768–60999 by default), where any process could take one between
//! the agent choosing it and the app listening on it. Ports are chosen at random, so agents sharing a machine
//! (as the scenarios' do) rarely choose the same one; never one this agent's apps already use, and only one that
//! is free when chosen. Rarely is not never: an app counts as serving only on a socket of its own (`listener`),
//! and goes on another port when a program took its own first.

use std::collections::BTreeSet;
use std::hash::BuildHasher;
use std::net::{Ipv4Addr, TcpListener};

/// The lowest port an app gets: below it are ports other software expects to have.
const LOWEST: u16 = 10_000;
/// How many ports to try before giving up.
const TRIES: u64 = 200;

/// A port for a web process, free now, outside the kernel's ephemeral range, and not in `taken`.
pub(crate) fn pick(taken: &BTreeSet<u16>) -> Result<u16, String> {
    let ranges = outside(ephemeral());
    let total: u64 = ranges.iter().map(|(low, high)| u64::from(high - low) + 1).sum();
    let random = std::collections::hash_map::RandomState::new();
    let candidates = (0..TRIES).filter_map(|attempt| {
        let n = random.hash_one(attempt).checked_rem(total)?;
        nth(&ranges, n)
    });
    pick_from(candidates, taken).ok_or_else(|| {
        format!("no free port for the app from {LOWEST} up, outside the kernel's ephemeral range")
    })
}

/// The first of `candidates` not in `taken` that nothing listens on.
fn pick_from(candidates: impl IntoIterator<Item = u16>, taken: &BTreeSet<u16>) -> Option<u16> {
    candidates
        .into_iter()
        .find(|port| !taken.contains(port) && TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok())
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

/// The ports from `LOWEST` up that the range `(start, end)` leaves, as inclusive ranges.
fn outside((start, end): (u16, u16)) -> Vec<(u16, u16)> {
    let mut ranges = Vec::new();
    if start > LOWEST {
        ranges.push((LOWEST, start - 1));
    }
    if end < u16::MAX {
        ranges.push((end.max(LOWEST - 1) + 1, u16::MAX));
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
    use super::*;

    #[test]
    fn never_picks_a_port_the_kernel_could_hand_to_another_process() {
        let (start, end) = ephemeral();
        for _ in 0..200 {
            let port = pick(&BTreeSet::new()).unwrap();
            assert!(port >= LOWEST, "{port}");
            assert!(!(start..=end).contains(&port), "{port} is in the ephemeral range {start}–{end}");
        }
    }

    #[test]
    fn never_picks_a_port_its_apps_use_or_something_listens_on() {
        let listening = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let busy = listening.local_addr().unwrap().port();
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        let used_by_an_app = 20_000;
        let taken = BTreeSet::from([used_by_an_app]);
        assert_eq!(pick_from([used_by_an_app, busy, free], &taken), Some(free));
        assert_eq!(pick_from([busy], &taken), None);
    }

    #[test]
    fn leaves_out_the_ephemeral_range_wherever_it_is() {
        assert_eq!(outside((32_768, 60_999)), [(10_000, 32_767), (61_000, 65_535)]);
        assert_eq!(outside((1_024, 65_535)), []);
        assert_eq!(outside((40_000, 65_535)), [(10_000, 39_999)]);
        assert_eq!(nth(&outside((32_768, 60_999)), 22_768), Some(61_000));
        assert_eq!(nth(&[(10_000, 10_001)], 2), None);
    }
}
