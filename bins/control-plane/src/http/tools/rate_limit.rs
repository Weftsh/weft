//! Per-IP rate limit for keyless tools (GCRA-style: one due-time per key).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const DEFAULT_REQUESTS: u32 = 30;
const DEFAULT_WINDOW: Duration = Duration::from_secs(60);

pub(super) struct Decision {
    pub allowed: bool,
    pub retry_after_seconds: u64,
    pub remaining: u32,
    pub limit: u32,
}

/// One due-time per IP. Shared by a tool handler for the life of the process.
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
        let Ok(mut due) = self.due.lock() else {
            return Decision {
                allowed: true,
                retry_after_seconds: 0,
                remaining: self.requests,
                limit: self.requests,
            };
        };
        let previous = due.get(key).copied().unwrap_or(now - self.window);
        let floor = now.checked_sub(self.window).unwrap_or(now);
        let candidate = previous + self.interval;
        let next = if candidate > floor + self.interval { candidate } else { floor + self.interval };
        if next > now {
            // Rounded up: asked again a moment sooner, it is refused again.
            let retry = u64::try_from((next - now).as_millis().div_ceil(1_000)).unwrap_or(u64::MAX);
            return Decision {
                allowed: false,
                retry_after_seconds: retry,
                remaining: 0,
                limit: self.requests,
            };
        }
        due.insert(key.to_owned(), next);
        let elapsed = now.saturating_duration_since(next.checked_sub(self.window).unwrap_or(next));
        let used = ((elapsed.as_millis() as u64) / self.interval.as_millis().max(1) as u64)
            .min(u64::from(self.requests)) as u32;
        let remaining = self.requests.saturating_sub(used.max(1));
        if due.len() > 10_000 {
            due.retain(|_, t| *t + self.window > now);
        }
        Decision { allowed: true, retry_after_seconds: 0, remaining, limit: self.requests }
    }
}
