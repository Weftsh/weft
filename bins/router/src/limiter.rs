//! Each address's count under its project's rate limit (decision 0056): one due time an address (GCRA), an
//! IPv6 address counted by its /64. Addresses whose time has passed count for nothing and are dropped when
//! the router counts too many at once; past that, the half nearest their due time are forgotten, which hands
//! each of them back no more than its burst, so a flood from many addresses cannot run the server out of memory.

use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_domain::{RateCounts, RateLimit, Timestamp, rate_key};

/// How many addresses a router counts at once.
pub(crate) const MOST_COUNTED: usize = 100_000;

/// Each project's addresses, and when each one's next request is due, under one lock.
#[derive(Debug)]
pub(crate) struct Limiter {
    counts: Mutex<RateCounts<(String, IpAddr)>>,
}

impl Default for Limiter {
    fn default() -> Self {
        Self::counting_at_most(MOST_COUNTED)
    }
}

impl Limiter {
    pub(crate) fn counting_at_most(most: usize) -> Self {
        Self { counts: Mutex::new(RateCounts::counting_at_most(most)) }
    }

    /// One request from `visitor` to `project` at `now`, under `limit`: let through, or how long until it may
    /// ask again.
    pub(crate) fn take(
        &self,
        project: &str,
        visitor: IpAddr,
        limit: &RateLimit,
        now: Timestamp,
    ) -> Result<(), Duration> {
        let key = (project.to_owned(), rate_key(visitor));
        self.counts.lock().unwrap_or_else(PoisonError::into_inner).take(key, limit, now)
    }

    #[cfg(test)]
    pub(crate) fn counted(&self) -> usize {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner).counted()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn counts_each_project_and_each_address_apart_and_an_ipv6_host_by_its_64() {
        let limiter = Limiter::default();
        let limit = RateLimit::new(1, 60).unwrap();
        let now = Timestamp::from_millis(1_000);
        assert_eq!(limiter.take("prj_a", ip("203.0.113.7"), &limit, now), Ok(()));
        assert_eq!(limiter.take("prj_a", ip("203.0.113.7"), &limit, now), Err(Duration::from_secs(60)));
        assert_eq!(limiter.take("prj_b", ip("203.0.113.7"), &limit, now), Ok(()), "another project");
        assert_eq!(limiter.take("prj_a", ip("203.0.113.8"), &limit, now), Ok(()), "another address");
        assert_eq!(limiter.take("prj_a", ip("2001:db8:0:1::1"), &limit, now), Ok(()));
        assert!(limiter.take("prj_a", ip("2001:db8:0:1::ffff"), &limit, now).is_err(), "the same /64");
        assert_eq!(limiter.take("prj_a", ip("2001:db8:0:2::1"), &limit, now), Ok(()), "the next /64");
    }

    #[test]
    fn counting_too_many_at_once_forgets_the_passed_then_those_that_owe_least() {
        let limiter = Limiter::counting_at_most(4);
        let limit = RateLimit::new(1, 60).unwrap();
        let start = Timestamp::from_millis(0);
        for n in 0..4u64 {
            let at = start.plus(Duration::from_secs(n * 10));
            limiter
                .take("prj_a", IpAddr::from([198, 51, 100, u8::try_from(n).unwrap()]), &limit, at)
                .unwrap();
        }
        assert_eq!(limiter.counted(), 4);
        // A minute and five seconds in, the first is free again; the rest owe 5, 15 and 25 seconds.
        let later = start.plus(Duration::from_secs(65));
        limiter.take("prj_a", ip("203.0.113.7"), &limit, later).unwrap();
        assert_eq!(limiter.counted(), 3, "the two that owed least went, and the newcomer came");
        assert!(
            limiter.take("prj_a", ip("198.51.100.3"), &limit, later).is_err(),
            "the one that owes most is kept"
        );
        assert!(limiter.take("prj_a", ip("203.0.113.7"), &limit, later).is_err(), "and the newcomer");
        assert_eq!(
            limiter.take("prj_a", ip("198.51.100.1"), &limit, later),
            Ok(()),
            "forgotten: its burst again"
        );
    }
}
