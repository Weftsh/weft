//! When an install is made (decision 0180): the control plane's clock in milliseconds, and later each time it is asked,
//! so a server installed twice within a millisecond, or after the clock steps back, has its later key the newer.

use std::sync::atomic::{AtomicU64, Ordering};

use weft_domain::Timestamp;

// The newest stamp handed out by this control plane. It limits nobody: it only ever moves on.
// ast-grep-ignore: count-for-everybody
static LAST: AtomicU64 = AtomicU64::new(0);

/// The stamp for an install made `now`: `now` itself, unless that is no later than the last one handed out.
pub(crate) fn install_stamp(now: Timestamp) -> u64 {
    let next = |last: u64| now.as_millis().max(last.saturating_add(1));
    let last = LAST.update(Ordering::Relaxed, Ordering::Relaxed, next);
    next(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stamp_is_later_than_the_last_whatever_the_clock_says() {
        let first = install_stamp(Timestamp::from_millis(5_000_000_000_000));
        let again = install_stamp(Timestamp::from_millis(5_000_000_000_000));
        let behind = install_stamp(Timestamp::from_millis(1_000));
        assert!(first >= 5_000_000_000_000 && again > first && behind > again, "{first} {again} {behind}");
        let ahead = install_stamp(Timestamp::from_millis(6_000_000_000_000));
        assert_eq!(ahead, 6_000_000_000_000, "the clock itself once it is ahead of the last");
    }
}
