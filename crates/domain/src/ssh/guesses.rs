//! Which address to block after failed SSH sign-ins, and which never is (decision 2042).

use crate::{IpNet, Timestamp, canonical, rate_key};
use core::net::{IpAddr, Ipv6Addr};
use std::collections::VecDeque;
use std::time::Duration;

/// How many failures from one address within `GUESS_WINDOW` block it.
pub const GUESSES: usize = 5;
pub const GUESS_WINDOW: Duration = Duration::from_secs(10 * 60);
pub const BLOCK_LENGTH: Duration = Duration::from_secs(10 * 60);
/// How long after a sign-in its address is not blocked, however often it fails.
pub const KNOWN_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How many addresses are remembered for their failures, and apart from them for their sign-ins, so that no number
/// of guessers makes a server forget who works on it.
pub const MOST_GUESSERS: usize = 4096;
pub const MOST_KNOWN: usize = 1024;

/// Let no new SSH connection in from `address` before `until`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    /// An IPv4 address alone, or the /64 of an IPv6 address.
    pub address: IpNet,
    pub until: Timestamp,
}

/// The failed sign-ins of one server and those that worked, by `rate_key`.
#[derive(Debug, Default)]
pub struct Guesses {
    guessers: Recent<Standing>,
    known: Recent<Timestamp>,
}

#[derive(Debug)]
enum Standing {
    /// When it failed, all within `GUESS_WINDOW` of each other and fewer than `GUESSES`.
    Failed(Vec<Timestamp>),
    BlockedAt(Timestamp),
}

impl Guesses {
    /// Somebody signed in. From a blocked address, over a connection that was open already, that ends the block
    /// (decision 2042).
    pub fn signed_in(&mut self, from: IpAddr, at: Timestamp) {
        let key = rate_key(from);
        self.guessers.take(key);
        // The later of the two: a clock set back does not make a known address unknown sooner.
        let last = self.known.take(key).map_or(at, |before| before.max(at));
        self.known.put(key, last, MOST_KNOWN);
    }

    /// A sign-in failed: the block that follows from it, if one does.
    pub fn failed(&mut self, from: IpAddr, at: Timestamp) -> Option<Block> {
        let key = rate_key(from);
        if is_loopback(from) || self.is_known(key, at) || self.is_blocked(key, at) {
            return None;
        }
        let mut failures = match self.guessers.take(key) {
            Some(Standing::Failed(failures)) => failures,
            Some(Standing::BlockedAt(_)) | None => Vec::new(),
        };
        failures.retain(|&failure| near(failure, at));
        failures.push(at);
        if failures.len() < GUESSES {
            self.guessers.put(key, Standing::Failed(failures), MOST_GUESSERS);
            return None;
        }
        self.guessers.put(key, Standing::BlockedAt(at), MOST_GUESSERS);
        Some(block(key, at))
    }

    /// The blocks that hold at `at`.
    pub fn blocks(&self, at: Timestamp) -> Vec<Block> {
        let block = |(key, standing): &(IpAddr, Standing)| match standing {
            Standing::BlockedAt(start) if standing.blocks(at) => Some(block(*key, *start)),
            _ => None,
        };
        self.guessers.entries.iter().filter_map(block).collect()
    }

    fn is_known(&self, key: IpAddr, at: Timestamp) -> bool {
        self.known.get(key).is_some_and(|&last| at.since(last) <= KNOWN_FOR)
    }

    fn is_blocked(&self, key: IpAddr, at: Timestamp) -> bool {
        self.guessers.get(key).is_some_and(|standing| standing.blocks(at))
    }
}

impl Standing {
    fn blocks(&self, at: Timestamp) -> bool {
        matches!(self, Self::BlockedAt(start) if at < start.plus(BLOCK_LENGTH) && near(*start, at))
    }
}

/// Whether two times are within `GUESS_WINDOW`, whichever is first. A time further ahead than that was told before
/// the clock was set back, and counts no more.
fn near(one: Timestamp, other: Timestamp) -> bool {
    one.since(other).max(other.since(one)) <= GUESS_WINDOW
}

/// Loopback, and the rest of the /64 that `::1` is in: a block of that would hold `::1` too.
fn is_loopback(ip: IpAddr) -> bool {
    canonical(ip).is_loopback() || rate_key(ip) == IpAddr::V6(Ipv6Addr::UNSPECIFIED)
}

fn block(key: IpAddr, start: Timestamp) -> Block {
    Block { address: net(key), until: start.plus(BLOCK_LENGTH) }
}

/// Everything `rate_key` counts as `key`.
fn net(key: IpAddr) -> IpNet {
    let alone = IpNet::host(key);
    if key.is_ipv6() { IpNet::new(key, 64).unwrap_or(alone) } else { alone }
}

/// What is remembered of the addresses told of last. The front was told of longest ago, whatever the clock said, and
/// goes first.
#[derive(Debug)]
struct Recent<T> {
    entries: VecDeque<(IpAddr, T)>,
}

impl<T> Default for Recent<T> {
    fn default() -> Self {
        Self { entries: VecDeque::new() }
    }
}

impl<T> Recent<T> {
    fn get(&self, key: IpAddr) -> Option<&T> {
        self.entries.iter().find(|(address, _)| *address == key).map(|(_, kept)| kept)
    }

    fn take(&mut self, key: IpAddr) -> Option<T> {
        let place = self.entries.iter().position(|(address, _)| *address == key)?;
        self.entries.remove(place).map(|(_, kept)| kept)
    }

    fn put(&mut self, key: IpAddr, kept: T, most: usize) {
        self.entries.push_back((key, kept));
        if self.entries.len() > most {
            self.entries.pop_front();
        }
    }
}

#[cfg(test)]
#[path = "guesses_tests.rs"]
mod tests;
