//! What one caller, team or visitor may have the control plane do for it in a minute, where the thing costs somebody
//! something (a mail sent, an event forwarded) and the API's own rate (decision 0184) is no measure of it. Each is
//! counted against whoever asks, never one count for everybody, which any one of them could spend for all the rest;
//! behind it a higher count for the whole control plane bounds what many of them cost together. A caller takes its
//! turn once nothing else can refuse it, so what a refusal cost nothing counts nothing.

use std::time::Duration;

use weft_domain::{RateLimit, Timestamp};

use crate::api_limits::ApiCounts;

/// One such thing, and how many of it a minute.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Quota {
    /// What is counted: each has counts of its own.
    pub(crate) what: &'static str,
    /// From each caller, team or visitor.
    pub(crate) each: u32,
    /// From all of them, on one control plane.
    pub(crate) together: u32,
}

/// What everyone has asked for this minute, held by the state: a control plane's own count.
#[derive(Debug, Default)]
pub(crate) struct Quotas(ApiCounts);

impl Quotas {
    /// Takes one of `quota` for `whose`: let through, or how long until it may ask again. Their own share is taken
    /// first, so one that has used it up spends nothing of what is everyone's.
    pub(crate) fn take(&self, quota: &Quota, whose: &str, now: Timestamp) -> Result<(), Duration> {
        let Quota { what, each, together } = quota;
        for (key, most) in [(format!("{what}\n{whose}"), *each), ((*what).to_owned(), *together)] {
            if let Ok(limit) = RateLimit::new(most, 60) {
                self.0.take(key, &limit, now)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAILS: Quota = Quota { what: "mails", each: 2, together: 3 };

    fn at(seconds: u64) -> Timestamp {
        Timestamp::from_millis(120_000 + seconds * 1_000)
    }

    #[test]
    fn one_that_spends_its_share_leaves_the_others_theirs_up_to_what_all_may_have() {
        let quotas = Quotas::default();
        assert_eq!(quotas.take(&MAILS, "a", at(0)), Ok(()));
        assert_eq!(quotas.take(&MAILS, "a", at(0)), Ok(()));
        for _ in 0..10 {
            assert!(quotas.take(&MAILS, "a", at(0)).is_err(), "its own share is spent, and nobody else's");
        }
        assert_eq!(quotas.take(&MAILS, "b", at(0)), Ok(()));
        assert!(quotas.take(&MAILS, "c", at(0)).is_err(), "all three are spent");
        assert_eq!(quotas.take(&Quota { what: "events", ..MAILS }, "a", at(0)), Ok(()), "another thing");
        assert_eq!(quotas.take(&MAILS, "a", at(60)), Ok(()), "a minute on");
    }
}
