use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use weft_domain::Timestamp;
use weft_ports::Clock;

/// A clock that moves only when a test moves it.
#[derive(Debug, Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub const fn at(millis: u64) -> Self {
        Self(AtomicU64::new(millis))
    }

    pub fn advance(&self, by: Duration) {
        let millis = u64::try_from(by.as_millis()).unwrap_or(u64::MAX);
        self.0.fetch_add(millis, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(self.0.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_only_when_advanced() {
        let clock = ManualClock::at(5);
        assert_eq!(clock.now().as_millis(), 5);
        clock.advance(Duration::from_secs(1));
        assert_eq!(clock.now().as_millis(), 1_005);
    }
}
