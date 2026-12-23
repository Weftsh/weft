//! Many callers counted under a rate limit (decisions 0056, 0184): one due time a key (GCRA, `RateLimit::take`).
//! Keys whose time has passed count for nothing and are dropped once too many are counted at once; past that, the
//! half nearest their due time are forgotten, which hands each of them back no more than its burst, so a flood of
//! new keys cannot run the process that counts them out of memory.

use core::hash::Hash;
use core::time::Duration;
use std::collections::HashMap;

use crate::{RateLimit, Timestamp};

/// When each key's next request is due. A router counts a project's visitors by address, a control plane its
/// callers by who they are; whoever holds it holds it under one lock, so each `take` sees the one before.
#[derive(Debug, Clone)]
pub struct RateCounts<K> {
    due: HashMap<K, Timestamp>,
    most: usize,
}

impl<K: Eq + Hash> RateCounts<K> {
    /// Counts that hold at most `most` keys at once (two at the least).
    pub fn counting_at_most(most: usize) -> Self {
        Self { due: HashMap::new(), most: most.max(2) }
    }

    /// One request from `key` at `now`, under `limit`: let through, or how long until it may ask again.
    pub fn take(&mut self, key: K, limit: &RateLimit, now: Timestamp) -> Result<(), Duration> {
        let due = self.due.get(&key).copied();
        let next = limit.take(due, now)?;
        if due.is_none() && self.due.len() >= self.most {
            self.forget(now, self.most / 2);
        }
        self.due.insert(key, next);
        Ok(())
    }

    /// How many more requests `key` may make at `now`, all at once.
    pub fn left(&self, key: &K, limit: &RateLimit, now: Timestamp) -> u32 {
        limit.left(self.due.get(key).copied(), now)
    }

    /// How many keys are counted now.
    pub fn counted(&self) -> usize {
        self.due.len()
    }

    /// Drops every key whose time has passed and, while more than `keep` are left, the ones nearest their due
    /// time: those that owe the least.
    fn forget(&mut self, now: Timestamp, keep: usize) {
        let mut dues: Vec<Timestamp> = self.due.values().copied().filter(|due| *due > now).collect();
        let cut = match dues.len().checked_sub(keep + 1) {
            // The latest of those to forget: everything due after it stays, ties at it going too, so never more
            // than `keep` stay.
            Some(nth) => *dues.select_nth_unstable(nth).1,
            None => now,
        };
        self.due.retain(|_, due| *due > cut);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> Timestamp {
        Timestamp::from_millis(0).plus(Duration::from_secs(seconds))
    }

    #[test]
    fn holds_each_key_to_its_own_limit() {
        let mut counts = RateCounts::counting_at_most(10);
        let limit = RateLimit::new(2, 60).unwrap();
        assert_eq!(counts.take("tok_a", &limit, at(0)), Ok(()));
        assert_eq!(counts.take("tok_a", &limit, at(0)), Ok(()), "two at once: its burst");
        assert_eq!(counts.take("tok_a", &limit, at(0)), Err(Duration::from_secs(30)));
        assert_eq!(counts.take("tok_b", &limit, at(0)), Ok(()), "another key");
        assert_eq!(counts.take("tok_a", &limit, at(30)), Ok(()), "one back each half minute");
        assert_eq!(counts.take("tok_a", &limit, at(30)), Err(Duration::from_secs(30)));
        assert_eq!(counts.counted(), 2);
    }

    #[test]
    fn says_how_many_more_a_key_may_make_as_it_will_be_let_through() {
        let mut counts = RateCounts::counting_at_most(10);
        // The second's share is not whole milliseconds (60 s over 7), so it is a request short all at once.
        for (requests, at_once) in [(30, 30), (7, 6), (1, 1)] {
            let limit = RateLimit::new(requests, 60).unwrap();
            for left in (0..at_once).rev() {
                assert_eq!(counts.left(&requests, &limit, at(0)), left + 1);
                assert_eq!(counts.take(requests, &limit, at(0)), Ok(()));
            }
            assert_eq!(counts.left(&requests, &limit, at(0)), 0);
            assert!(counts.take(requests, &limit, at(0)).is_err(), "refused once none were left");
            assert_eq!(counts.left(&requests, &limit, at(60)), at_once, "all back a minute later");
        }
    }

    #[test]
    fn counting_too_many_at_once_forgets_the_passed_then_those_that_owe_least() {
        let mut counts = RateCounts::counting_at_most(4);
        let limit = RateLimit::new(1, 60).unwrap();
        for n in 0..4u64 {
            counts.take(n, &limit, at(n * 10)).unwrap();
        }
        assert_eq!(counts.counted(), 4);
        // A minute and five seconds in, the first is free again; the rest owe 5, 15 and 25 seconds.
        counts.take(9, &limit, at(65)).unwrap();
        assert_eq!(counts.counted(), 3, "the two that owed least went, and the newcomer came");
        assert!(counts.take(3, &limit, at(65)).is_err(), "the one that owes most is kept");
        assert!(counts.take(9, &limit, at(65)).is_err(), "and the newcomer");
        assert_eq!(counts.take(1, &limit, at(65)), Ok(()), "forgotten: its burst again");
    }

    #[test]
    fn a_key_already_counted_is_never_a_reason_to_forget() {
        let mut counts = RateCounts::counting_at_most(2);
        let limit = RateLimit::new(3, 60).unwrap();
        counts.take('a', &limit, at(0)).unwrap();
        counts.take('b', &limit, at(0)).unwrap();
        counts.take('a', &limit, at(0)).unwrap();
        counts.take('b', &limit, at(0)).unwrap();
        assert_eq!(counts.counted(), 2, "full, and nothing new came");
        assert!(counts.take('a', &limit, at(0)).is_ok() && counts.take('a', &limit, at(0)).is_err());
    }
}
