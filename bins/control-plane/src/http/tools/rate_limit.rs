//! Per-IP rate limit for keyless tools (GCRA: one due-time per key).

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const DEFAULT_REQUESTS: u32 = 30;
const DEFAULT_WINDOW: Duration = Duration::from_secs(60);

pub(super) struct Decision {
    pub allowed: bool,
    pub retry_after_seconds: u64,
    pub remaining: u32,
    pub limit: u32,
}

/// One due-time per IP: when all it has asked for would be paid off, each request costing one interval. It may run a
/// window ahead of now and no further. Shared by a tool handler for the life of the process.
pub(super) struct IpRateLimiter {
    due: Mutex<HashMap<String, Instant>>,
    requests: u32,
    window: Duration,
    interval: Duration,
}

impl IpRateLimiter {
    pub(super) fn new() -> Self {
        Self::a_minute(DEFAULT_REQUESTS)
    }

    pub(super) fn a_minute(requests: u32) -> Self {
        Self {
            due: Mutex::new(HashMap::new()),
            requests,
            window: DEFAULT_WINDOW,
            interval: DEFAULT_WINDOW / requests,
        }
    }

    pub(super) fn take(&self, key: &str, now: Instant) -> Decision {
        let mut due = self.due.lock().unwrap_or_else(PoisonError::into_inner);
        // Counted forward from now: a machine up for less than the window has no moment a window ago.
        let next = due.get(key).copied().filter(|owed| *owed > now).unwrap_or(now) + self.interval;
        let ahead = next - now;
        if ahead > self.window {
            // Rounded up to a whole second: asked again a moment sooner, it is refused again.
            let retry = (ahead - self.window).as_nanos().div_ceil(1_000_000_000);
            return Decision {
                allowed: false,
                retry_after_seconds: u64::try_from(retry).unwrap_or(u64::MAX),
                remaining: 0,
                limit: self.requests,
            };
        }
        due.insert(key.to_owned(), next);
        if due.len() > 10_000 {
            due.retain(|_, owed| *owed > now);
        }
        let used = ahead.as_nanos().div_ceil(self.interval.as_nanos().max(1));
        let remaining = self.requests.saturating_sub(u32::try_from(used).unwrap_or(u32::MAX));
        Decision { allowed: true, retry_after_seconds: 0, remaining, limit: self.requests }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_windows_requests_at_once_says_how_many_are_left_and_refuses_the_next() {
        let limiter = IpRateLimiter::a_minute(30);
        let now = Instant::now();
        for left in (0..30).rev() {
            let taken = limiter.take("203.0.113.9", now);
            assert!(taken.allowed);
            assert_eq!(taken.remaining, left);
        }
        let refused = limiter.take("203.0.113.9", now);
        assert!(!refused.allowed);
        assert_eq!(refused.retry_after_seconds, 2);
        assert!(limiter.take("203.0.113.10", now).allowed, "another address has its own");
        assert!(limiter.take("203.0.113.9", now + Duration::from_secs(2)).allowed);
        assert_eq!(limiter.take("203.0.113.9", now + Duration::from_secs(600)).remaining, 29);
    }

    #[test]
    fn never_says_to_ask_again_in_no_time() {
        let limiter = IpRateLimiter::a_minute(1);
        let now = Instant::now();
        assert!(limiter.take("203.0.113.9", now).allowed);
        for early in [Duration::from_nanos(1), Duration::from_micros(500), Duration::from_millis(999)] {
            let refused = limiter.take("203.0.113.9", now + DEFAULT_WINDOW - early);
            assert!(!refused.allowed);
            assert_eq!(refused.retry_after_seconds, 1, "{early:?} early");
        }
        assert!(limiter.take("203.0.113.9", now + DEFAULT_WINDOW).allowed);
    }
}
