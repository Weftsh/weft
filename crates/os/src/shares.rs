//! How many connections one address may hold open at a program: its part of the files the program may have open, which
//! each connection takes one of. Whoever held enough of them would leave nobody else a way in. An address has an eighth
//! of them, some 8,000 connections in a program as Weft installs it (decision 0204): far more than an office or a phone
//! network behind one address opens, and never the whole.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// One address's part of the files a program may have open: one in this many.
const SHARE: u64 = 8;

/// What an address may hold however few files the program may open: a page and all it loads, for a good many people.
const AT_LEAST: usize = 128;

/// How often a refusal is written to the program's log at most: whoever is refused asks again at once.
const SAID_EVERY: Duration = Duration::from_secs(60);

/// How many connections each address has open.
type Open = Arc<Mutex<BTreeMap<IpAddr, usize>>>;

/// The connections open now, by the address each is counted under.
#[derive(Debug)]
pub struct Shares {
    open: Open,
    most: usize,
    said: Mutex<Option<Instant>>,
}

impl Shares {
    /// Holds each address to its part of the files this process may have open now.
    pub fn of_this_process() -> Self {
        let files = rustix::process::getrlimit(rustix::process::Resource::Nofile);
        Self::within(files.current.unwrap_or(u64::MAX))
    }

    /// Holds each address to its part of the `files` a program may have open.
    pub fn within(files: u64) -> Self {
        let share = usize::try_from(files / SHARE).unwrap_or(usize::MAX);
        Self::at_most(share.max(AT_LEAST))
    }

    pub fn at_most(most: usize) -> Self {
        Self { open: Arc::default(), most, said: Mutex::default() }
    }

    /// A place for one more connection counted under `address`, until it is dropped, or none when it holds its part.
    pub fn one_more(&self, address: IpAddr) -> Option<Place> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let held = open.entry(address).or_default();
        if *held >= self.most {
            return None;
        }
        *held += 1;
        Some(Place { held: Some((Arc::clone(&self.open), address)) })
    }

    /// Says in the log of `program` that it closed a connection from `peer`, once a minute at most.
    pub fn say_refused(&self, program: &str, peer: IpAddr) {
        let mut said = self.said.lock().unwrap_or_else(PoisonError::into_inner);
        if said.is_none_or(|last| last.elapsed() >= SAID_EVERY) {
            *said = Some(Instant::now());
            eprintln!(
                "weft {program} closed a connection from {peer}: it holds {} open already, as many as one address may",
                self.most
            );
        }
    }

    /// How many connections are counted now, of every address.
    pub fn open(&self) -> usize {
        self.open.lock().unwrap_or_else(PoisonError::into_inner).values().sum()
    }
}

/// One connection's place among its address's, given back when dropped.
#[derive(Debug)]
pub struct Place {
    held: Option<(Open, IpAddr)>,
}

impl Place {
    /// A place that counts for nobody: the connection of one who carries other people's.
    pub const fn uncounted() -> Self {
        Self { held: None }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let Some((open, address)) = &self.held else { return };
        let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(held) = open.get_mut(address) {
            *held = held.saturating_sub(1);
            if *held == 0 {
                open.remove(address);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_has_a_part_of_what_a_program_may_open_and_never_none() {
        let most = |files| Shares::within(files).most;
        assert_eq!([most(65_536), most(1_024), most(256)], [8_192, 128, 128]);
        assert!(Shares::of_this_process().most >= AT_LEAST);
    }

    #[test]
    fn a_place_given_back_is_there_for_the_next_and_nothing_stays_counted() {
        let shares = Shares::at_most(2);
        let (here, there) = (IpAddr::from([203, 0, 113, 7]), IpAddr::from([203, 0, 113, 8]));
        let first = shares.one_more(here).unwrap();
        let second = shares.one_more(here).unwrap();
        assert!(shares.one_more(here).is_none());
        let another = shares.one_more(there).expect("another address has its own");
        drop(first);
        let again = shares.one_more(here).expect("one that ends makes room for one");
        assert_eq!(shares.open(), 3);
        drop((second, another, again, Place::uncounted()));
        assert_eq!(shares.open(), 0);
        assert!(shares.open.lock().unwrap().is_empty(), "nor is its address kept");
    }
}
